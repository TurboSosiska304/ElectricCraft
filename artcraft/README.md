# ArtCraft / Crafting Hub listing metadata

This folder contains ready-to-use metadata for proposing ElectricCraft to the
ArtCraft ecosystem:

- `listing.json` — structured listing metadata for Crafting Hub (`craft.ing`)
  and for the ArtCraft Launcher community-app proposal.
- `launcher-entry.toml` — proposed `CraftApp` catalog values for
  `storytold/craft-launcher` (`AppKind::Community`, `mac_team = None`,
  open-only on macOS).
- `SUBMISSION.md` — copy-paste submission notes and the exact steps for
  Crafting Hub and ArtCraft Launcher. Russian version: [`SUBMISSION_ru.md`](SUBMISSION_ru.md).

Validate the metadata locally (also run in CI) with:

```bash
python3 scripts/check-artcraft.py
```

## Current release layout

Starting with the installer-enabled release, each tagged `v*` release contains:

| Platform | Assets |
|---|---|
| Linux x86_64 | `ElectricCraft-<ver>-linux-x86_64.tar.gz`, `.deb`, `.rpm` |
| Windows x86_64 | `ElectricCraft-<ver>-windows-x64-portable.zip`, `.msi` (Launcher-compatible `windows-x64` token and `-portable.zip`) |
| macOS universal | `ElectricCraft-<ver>-macos-universal.tar.gz`, `.dmg` (open-only, ad-hoc signed, not notarized) |
| All | `SHA256SUMS.txt` |

The macOS DMG is intentionally marked **open-only**: `mac_team` is `None`
until an Apple Developer ID certificate is available. The Launcher can open an
existing copy but will not install it automatically; manual DMG installation is
documented in the main README.

## Notes for maintainers

`mac_team = None` and `kind = community` are the two facts that require
maintainer attention during onboarding. Everything else (repo, bundle id,
publisher, icon, screenshots, `SHA256SUMS.txt`, installers) is prepared in this
repository. See [`../docs/ARTCRAFT.md`](../docs/ARTCRAFT.md) for the full
research notes and checklist.
