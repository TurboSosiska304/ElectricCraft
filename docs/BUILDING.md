# Building and releasing ElectricCraft

ElectricCraft builds as a normal Cargo workspace. Linux, Windows and macOS use
the same source; platform-specific dependencies are limited to `eframe`/`wgpu`/
`winit` requirements.

Russian version: [`BUILDING_ru.md`](BUILDING_ru.md).

## Requirements

- Rust stable (tested with `rustc 1.98.1`) with `cargo` and `rustup`.
- **Linux (Ubuntu/Debian):**
  ```bash
  sudo apt-get update
  sudo apt-get install -y --no-install-recommends \
    pkg-config libxkbcommon-dev libwayland-dev libx11-dev \
    libxcursor-dev libxi-dev libxrandr-dev libxinerama-dev \
    libgl1-mesa-dev
  ```
  Wayland/X11 runtime libraries are required depending on the session; `wgpu`
  uses Vulkan or a software Vulkan driver (`mesa-vulkan-drivers`).
- **Windows:** Rust MSVC toolchain (`x86_64-pc-windows-msvc`) and Visual Studio
  Build Tools with the Windows SDK. For MSI packaging, WiX Toolset v3
  (`candle.exe`/`light.exe`, present on GitHub `windows-latest` runners).
- **macOS:** Xcode Command Line Tools (`xcode-select --install`) and Rust
  stable. The universal build (`aarch64-apple-darwin` + `x86_64-apple-darwin`)
  is combined with `lipo`.

## Local build

```bash
# all workspace tests (96 tests; corpus tests are skipped when ../EWB512 is missing)
cargo test --locked --workspace

# debug build
cargo build --locked --workspace

# release build
cargo build --release --locked --workspace
cargo build --release --locked --workspace --target x86_64-unknown-linux-gnu
cargo build --release --locked --workspace --target x86_64-pc-windows-msvc
```

Binary locations after `cargo build --release`:

| Platform | Desktop app | CLI |
|---|---|---|
| Linux | `target/release/electriccraft` | `target/release/ec` |
| Windows | `target\x86_64-pc-windows-msvc\release\electriccraft.exe` | `target\x86_64-pc-windows-msvc\release\ec.exe` |
| macOS | `target/<target>/release/electriccraft` | `target/<target>/release/ec` |

The repository already contains Linux x86_64 binaries in `dist/electriccraft`
and `dist/ec`; `./run-electriccraft.sh <file>` launches the `dist/` app.

### Cross-target compile checks

On a Linux host you can check the other targets without linking:

```bash
rustup target add x86_64-pc-windows-msvc aarch64-apple-darwin x86_64-apple-darwin
cargo check --locked --workspace --target x86_64-pc-windows-msvc
cargo check --locked --workspace --target aarch64-apple-darwin
cargo check --locked --workspace --target x86_64-apple-darwin
```

The `cross-check` job in CI runs these commands.

## Packaging

### Portable archives

```bash
python3 scripts/package.py --platform linux-x86_64 --bin-dir target/release
python3 scripts/package.py --platform windows-x64 \
  --bin-dir target/x86_64-pc-windows-msvc/release --ext .exe
python3 scripts/package.py --platform macos-universal --bin-dir dist/macos-universal-bin
```

Archives include `electriccraft`, `ec`, README/LICENSE/TESTING/AGENTS,
`docs/format-notes.md` and `samples/`; Linux/macOS also include
`run-electriccraft.sh`. Output defaults to `dist/release/`.

### Linux `.deb` and `.rpm`

Packaging uses [nFPM](https://nfpm.goreleaser.com/) (`nfpm` binary on `PATH` or
`NFPM_BIN=/path/to/nfpm`):

```bash
scripts/package-linux.sh target/x86_64-unknown-linux-gnu/release dist/release
```

Outputs:

- `ElectricCraft-<ver>-linux-x86_64.deb`
- `ElectricCraft-<ver>-linux-x86_64.rpm`

Both install `/usr/bin/electriccraft`, `/usr/bin/ec`, a desktop entry
(`/usr/share/applications/electriccraft.desktop`), 512×512 icon
(`/usr/share/icons/hicolor/512x512/apps/electriccraft.png`), README, LICENSE and
`samples/` under `/usr/share/doc/electriccraft/`. `Depends: libc6` only.

### Windows `.msi`

```powershell
pwsh scripts/package-windows.ps1 -BinDir target\x86_64-pc-windows-msvc\release -OutDir dist\release
```

The WiX v3 source is `installer/windows/product.wxs`. It builds a per-user MSI
(`InstallScope="perUser"`, no UAC) into
`%LOCALAPPDATA%\Programs\ElectricCraft`, with Start-menu and desktop shortcuts
using `assets/icons/electriccraft.ico`, plus `ec.exe`, README, LICENSE and sample
schematics. Uninstall is available from Windows Apps & features. The MSI is not
Authenticode-signed; publisher metadata is `TurboSosiska304`.

### macOS open-only DMG

```bash
scripts/package-macos.sh dist/macos-universal-bin dist/release
```

Builds `ElectricCraft.app` containing the universal `electriccraft` and `ec`
binaries, `Info.plist` (bundle id `io.github.turbososka304.electriccraft`), an
`.icns` generated from `assets/icons/electriccraft-1024.png`, and a DMG with an
`Applications` shortcut. It is **ad-hoc signed only, not Developer ID signed or
notarized**. The app is intentionally open-only for ArtCraft Launcher
(`mac_team = None`): users install the DMG manually and open it with
right-click → Open / removing quarantine if Gatekeeper warns.

## CI: `.github/workflows/ci.yml`

Runs on pushes/PRs to `main` and `dev`, and manually (`workflow_dispatch`):

- `test` — matrix `ubuntu-latest`, `windows-latest`, `macos-latest`:
  `cargo test --locked --workspace`, `cargo check --locked --workspace
  --all-targets`, a release build and CLI smoke tests (`ec --version` and DC
  simulation of `samples/divider.ecsch`); Linux installs X11/Wayland/GL build
  dependencies.
- `cross-check` — `ubuntu-latest` compiles `--all-targets` for
  `x86_64-pc-windows-msvc`, `aarch64-apple-darwin` and `x86_64-apple-darwin`.

## CD: `.github/workflows/release.yml`

Triggered by a `v*` tag or manually (`workflow_dispatch`; manual runs build
artifacts without creating a release).

Builds run on native runners:

| Platform | Runner | Build | Release assets |
|---|---|---|---|
| Linux x86_64 | `ubuntu-latest` | `cargo build --release --locked --workspace --target x86_64-unknown-linux-gnu` | `ElectricCraft-<ver>-linux-x86_64.tar.gz`, `.deb`, `.rpm` |
| Windows x86_64 | `windows-latest` | `cargo build --release --locked --workspace --target x86_64-pc-windows-msvc` | `ElectricCraft-<ver>-windows-x64-portable.zip`, `.msi` |
| macOS universal | `macos-latest` | build `aarch64-apple-darwin` + `x86_64-apple-darwin`, `lipo -create` | `ElectricCraft-<ver>-macos-universal.tar.gz`, `.dmg` |

Linux additionally downloads nFPM 2.49.2 and runs `scripts/package-linux.sh`.
Windows runs `scripts/package-windows.ps1` with the preinstalled WiX v3.
macOS runs `scripts/package-macos.sh`. Every native job smoke-tests the release
CLI before packaging and verifies the produced files are non-empty.

When a `v*` tag is pushed, the `release` job downloads all archives/installers,
verifies the tag matches `[workspace.package].version` in `Cargo.toml`, writes
`SHA256SUMS.txt`, validates every asset/checksum/archive and the matching version
in `artcraft/listing.json` with `scripts/verify-release.py`, and publishes GitHub
Release `ElectricCraft v<version>` (re-running updates an existing release).

### How to publish a version

1. Bump `[workspace.package] version` in `Cargo.toml` (and `Cargo.lock`), update
   `artcraft/listing.json` asset filenames/version and docs.
2. Run `cargo test --locked --workspace` and
   `cargo build --release --locked --workspace`; refresh `dist/electriccraft` and
   `dist/ec` on Linux.
3. Commit, tag and push:
   ```bash
   git tag v0.0.7
   git push origin v0.0.7
   ```
4. Watch the `Release` workflow; verify the release contains all seven
   archives/installers plus `SHA256SUMS.txt`.

## Package-manager manifests (AUR / Homebrew / winget / Scoop)

`scripts/gen-package-manifests.py` turns a published release's
`SHA256SUMS.txt` into ready-to-commit manifests, using the version from
`Cargo.toml` (or `--version`):

```bash
python3 scripts/gen-package-manifests.py \
  --sums release-assets/SHA256SUMS.txt \
  --out release-assets/manifests
```

On every `v*` tag the release workflow runs this automatically and uploads the
result as the workflow artifact `ElectricCraft-manifests-v<ver>`. It is not
published to package-manager repositories automatically, because those need
maintainer accounts:

- `aur/PKGBUILD` and `aur/.SRCINFO` — for the AUR repository
  `ssh://aur@aur.archlinux.org/electriccraft-bin.git` (Arch account + SSH key
  required). Users then install with `yay -S electriccraft-bin` or
  `paru -S electriccraft-bin`. Check dependencies with `namcap` on Arch.
- `homebrew/Casks/electriccraft.rb` — copy to the `TurboSosiska304/homebrew-tap`
  repository under `Casks/`; users run `brew tap turbososka304/tap` and
  `brew install --cask electriccraft`. The cask contains open-only caveats
  because the DMG is ad-hoc signed and not notarized.
- `winget/manifests/t/TurboSosiska304/ElectricCraft/<ver>/` — copy into a fork
  of `microsoft/winget-pkgs` at the same path, validate with
  `winget validate --manifest <dir>`, and open a PR. Users then run
  `winget install --id TurboSosiska304.ElectricCraft -e`.
- `scoop/electriccraft.json` — add to a Scoop bucket repository; users add the
  bucket and run `scoop install electriccraft`.

If the application icon or desktop entry changes, run the generator against
the new tag so the AUR `sha256sums` stay in sync.

## Current packaging limitations

- Windows packages are unsigned (no Authenticode certificate).
- macOS DMG/app are ad-hoc signed and open-only (no Developer ID/notarization).
  The Launcher entry uses `mac_team = None` until a Developer ID is available.
- Linux packages are x86_64 `.deb`/`.rpm`/`tar.gz`; AppImage/Flatpak/arm64 Linux
  are not built yet.
- Only `id` values in `artcraft/listing.json` / `launcher-entry.toml` describe
  the community proposal; actual Launcher onboarding needs maintainer review —
  see [`ARTCRAFT.md`](ARTCRAFT.md).
