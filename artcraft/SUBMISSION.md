# Submitting ElectricCraft to Crafting Hub and ArtCraft Launcher

Russian version: [`SUBMISSION_ru.md`](SUBMISSION_ru.md).

The machine-readable metadata is in [`listing.json`](listing.json); the proposed
Launcher catalog record is in [`launcher-entry.toml`](launcher-entry.toml).
Both target release `v0.0.7`, which publishes Linux `.deb`/`.rpm`/`.tar.gz`,
Windows `.msi`/`.zip`, macOS universal open-only `.dmg`/`.tar.gz` and
`SHA256SUMS.txt`.

## 1. Crafting Hub (`craft.ing`) — browser sign-in required

There is no public API token for submission in this repository, so the final
submit click must be done by the project author while signed in.

1. Sign in at <https://craft.ing/submit> with the Crafting Hub account.
2. Choose **GitHub** (or **GitCraft**) and point it at
   `https://github.com/TurboSosiska304/ElectricCraft`; if the importer asks for
   a release, use the latest `v*` tag. Alternatively choose **List a project**
   and paste the repository URL.
3. Use these fields from `listing.json`:
   - **Name:** `ElectricCraft`
   - **Tagline:** `Schematic editor and circuit simulator`
   - **Category:** `developer-tools`
   - **License:** `MPL-2.0` — `https://github.com/TurboSosiska304/ElectricCraft/blob/main/LICENSE`
   - **Publisher / author:** `TurboSosiska304`
   - **Source / website:** `https://github.com/TurboSosiska304/ElectricCraft`
   - **Releases:** `https://github.com/TurboSosiska304/ElectricCraft/releases`
   - **Tags:** `electronics`, `schematic-editor`, `circuit-simulator`, `ewb`,
     `electronics-workbench`, `spice`, `rust`, `cli`, `mcp`
   - **Icon:** `assets/icons/electriccraft.png` (RAW URL is in `listing.json`
     under `icon_url`; 512×512, ≤256 KiB)
   - **Screenshots:** the five entries in `listing.json` (`screenshots[]`)
   - **Description:** the `description` string from `listing.json`
   - **Platforms:** Linux, Windows, macOS
4. Mention that macOS packages are currently **open-only** (ad-hoc signed, no
   Developer ID/notarization) and that the user installs the DMG manually.
5. Submit and keep the listing URL for the release notes.

This creates a Crafting Hub listing; it does **not** automatically add
ElectricCraft to the ArtCraft Launcher catalog.

## 2. ArtCraft Launcher community app — requires maintainer review

Community apps are pinned `CraftApp` entries with `AppKind::Community` in
`storytold/craft-launcher` (`crates/core/src/catalog.rs`). Adding or changing
one requires maintainer review and a new Launcher release, so it cannot be
self-published through metadata in this repository.

Open an issue (or ask a maintainer first) in
<https://github.com/storytold/craft-launcher> using this text:

```text
Title: Community app proposal: ElectricCraft

ElectricCraft is a native Rust schematic editor and mixed-mode circuit
simulator for Electronics Workbench 5.12 (.ewb) files, with an ewb-style
symbol set, virtual Word Generator / Logic Analyzer windows, a CLI (`ec`) and
an experimental stdio MCP server.

- Repository: https://github.com/TurboSosiska304/ElectricCraft
- License: MPL-2.0
- Author / publisher: TurboSosiska304
- Releases: https://github.com/TurboSosiska304/ElectricCraft/releases
- Checksums: every release ships SHA256SUMS.txt covering all seven assets.
- Proposed id: electriccraft
- Bundle id: io.github.turbososka304.electriccraft
- Category: developer-tools

Release assets (v0.0.7):
- Linux x86_64: ElectricCraft-0.0.7-linux-x86_64.deb / .rpm / .tar.gz
- Windows x86_64: ElectricCraft-0.0.7-windows-x64.msi (publisher
  TurboSosiska304, unsigned) / ElectricCraft-0.0.7-windows-x64-portable.zip
- macOS universal: ElectricCraft-0.0.7-macos-universal.dmg / .tar.gz

macOS is intentionally OPEN-ONLY: the .app is ad-hoc signed only, without an
Apple Developer ID or notarization. Proposed CraftApp values use
kind = community and mac_team = None; the DMG is for manual installation and
should not be auto-installed by the Launcher until a Developer ID exists.

Metadata and proposed catalog fields:
https://github.com/TurboSosiska304/ElectricCraft/tree/main/artcraft

Happy to adjust packaging or metadata to match Launcher requirements.
```

Attach or link these files in the proposal:

- `artcraft/listing.json`
- `artcraft/launcher-entry.toml` (proposed `CraftApp` values: `kind = "community"`,
  `repo = "TurboSosiska304/ElectricCraft"`,
  `bundle = "io.github.turbososka304.electriccraft"`,
  `msi_publisher = "TurboSosiska304"`, `mac_team = None` / empty = open-only)
- `assets/icons/electriccraft.png` (option D, 512×512; see
  `assets/icons/proposals/preview.png` for A–D)

Optional: propose an addition to the **Third-Party Apps** section of
<https://github.com/storytold/craft-wiki> or ask in the ArtCraft Discord
(<https://discord.gg/artcraft>).

## 3. Maintainer checklist for onboarding

- [ ] Review Windows MSI metadata (`TurboSosiska304`) and note it is unsigned.
- [ ] Confirm `mac_team = None` means **open-only**: Launcher opens an existing
      copy and links to releases, but does not install the macOS DMG.
- [ ] Confirm `kind = community` and pin the `CraftApp` entry in
      `crates/core/src/catalog.rs`.
- [ ] Verify `SHA256SUMS.txt` covers all seven release assets.
- [ ] Include the icon (PNG ≤512×512, ≤256 KiB), screenshots and description in
      the catalog/Launcher UI.
- [ ] Ship a Launcher release with the new catalog and announce it.

## What is still manual / future work

- The `craft.ing/submit` form click requires browser sign-in as the author.
- Launcher catalog inclusion requires maintainer review and a Launcher release.
- macOS auto-install becomes possible only after signing/notarizing with an
  Apple Developer ID and updating `mac_team` + metadata.
- Windows MSI is not Authenticode-signed; macOS app is not Developer ID signed
  or notarized.
