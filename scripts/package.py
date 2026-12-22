#!/usr/bin/env python3
"""Package ElectricCraft release binaries and documentation for one platform.

Usage (from the repository root):
    python3 scripts/package.py --platform linux-x86_64 --bin-dir target/release
    python3 scripts/package.py --platform windows-x64 --bin-dir target/release --ext .exe
    python3 scripts/package.py --platform macos-universal --bin-dir dist/macos-universal-bin

The output archive is written to dist/release/ElectricCraft-<version>-<platform>.<ext>
(Windows: ElectricCraft-<version>-windows-x64-portable.zip).
"""

from __future__ import annotations

import argparse
import os
import re
import shutil
import stat
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def cargo_version() -> str:
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    match = re.search(r'^\[workspace\.package\][^\[]*?^version\s*=\s*"([^"]+)"', text, re.M | re.S)
    if not match:
        match = re.search(r'^version\s*=\s*"([^"]+)"', text, re.M)
    if not match:
        raise SystemExit("could not read workspace version from Cargo.toml")
    return match.group(1)


def copy_file(src: Path, dst: Path, mode: int = 0o644) -> None:
    if not src.is_file():
        raise SystemExit(f"missing required file: {src}")
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(src, dst)
    os.chmod(dst, mode)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bins-dir", "--bin-dir", dest="bin_dir", required=True,
                        help="directory containing the built electriccraft and ec binaries")
    parser.add_argument("--platform", required=True,
                        help="archive platform label, e.g. linux-x86_64, windows-x64, macos-universal")
    parser.add_argument("--version", default=None, help="version (defaults to Cargo.toml workspace version)")
    parser.add_argument("--out-dir", default=str(ROOT / "dist" / "release"),
                        help="directory for the output archive")
    parser.add_argument("--ext", default="", help='executable suffix ("" or ".exe")')
    args = parser.parse_args()

    version = args.version or cargo_version()
    platform = args.platform
    ext = args.ext
    bin_dir = Path(args.bin_dir)
    if not bin_dir.is_absolute():
        bin_dir = ROOT / bin_dir
    out_dir = Path(args.out_dir)
    if not out_dir.is_absolute():
        out_dir = ROOT / out_dir
    out_dir.mkdir(parents=True, exist_ok=True)

    stem = f"ElectricCraft-{version}-{platform}"
    is_windows = platform.lower().startswith("windows")
    archive_path = out_dir / (
        (stem + "-portable.zip") if is_windows else (stem + ".tar.gz")
    )

    with tempfile.TemporaryDirectory(prefix="ec-package-") as tmp:
        stage = Path(tmp)
        # Executables
        copy_file(bin_dir / f"electriccraft{ext}", stage / f"electriccraft{ext}", 0o755)
        copy_file(bin_dir / f"ec{ext}", stage / f"ec{ext}", 0o755)
        # Docs
        for name in ("README.md", "LICENSE", "TESTING.md", "AGENTS.md"):
            copy_file(ROOT / name, stage / name, 0o644)
        # Format notes + samples
        copy_file(ROOT / "docs" / "format-notes.md", stage / "docs" / "format-notes.md", 0o644)
        samples = ROOT / "samples"
        if samples.is_dir():
            for p in sorted(samples.iterdir()):
                if p.is_file():
                    copy_file(p, stage / "samples" / p.name, 0o644)
        if not is_windows:
            # Launcher helper is useful for tar.gz builds.
            copy_file(ROOT / "run-electriccraft.sh", stage / "run-electriccraft.sh", 0o755)

        if is_windows:
            with zipfile.ZipFile(archive_path, "w", compression=zipfile.ZIP_DEFLATED) as zf:
                for path in sorted(stage.rglob("*")):
                    if path.is_file():
                        rel = path.relative_to(stage).as_posix()
                        info = zipfile.ZipInfo(f"{stem}/{rel}")
                        info.external_attr = (0o755 if rel.endswith(".exe") else 0o644) << 16
                        info.compress_type = zipfile.ZIP_DEFLATED
                        zf.writestr(info, path.read_bytes())
        else:
            with tarfile.open(archive_path, "w:gz") as tf:
                for path in sorted(stage.rglob("*")):
                    if path.is_file():
                        rel = path.relative_to(stage).as_posix()
                        info = tf.gettarinfo(str(path), arcname=f"{stem}/{rel}")
                        info.uid = 0
                        info.gid = 0
                        info.uname = "root"
                        info.gname = "root"
                        mode = 0o755 if (rel in {"electriccraft", "ec", "run-electriccraft.sh"}) else 0o644
                        info.mode = mode
                        with path.open("rb") as fh:
                            tf.addfile(info, fh)

    print(archive_path)
    return 0


if __name__ == "__main__":
    sys.exit(main())
