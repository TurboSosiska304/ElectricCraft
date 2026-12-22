# ElectricCraft and the ArtCraft ecosystem: community app readiness

Checked on 21 December 2026 against the public repositories
`storytold/craft-launcher`, `storytold/craft-wiki` and `craft.ing`.
Russian version: [`ARTCRAFT_ru.md`](ARTCRAFT_ru.md).

## Short answer

Yes, ElectricCraft can be proposed as a community project/app, at two levels:

1. **Crafting Hub (`craft.ing`) — ready to submit.** On
   `https://craft.ing/submit` there are options to start from a public GitHub
   repository ("GitHub" / GitCraft), upload a file, or list an external project
   link. ElectricCraft is public, MPL-2.0, has README/screenshots/icon/releases
   and is suitable for a Hub/Extensions listing. Submission requires signing in
   to a Crafting Hub account in a browser; there is no public submission token in
   this repository, so the form has not been auto-submitted.
2. **ArtCraft Launcher community app — possible after maintainer review.** The
   current community apps (SolidCraft, MailCraft, NoteCraft) are pinned entries
   in `storytold/craft-launcher` (`crates/core/src/catalog.rs`, `CraftApp` with
   `AppKind::Community`). The signed/hosted catalog documentation
   (`docs/hosted-catalog.md`) states that adding or changing a community app
   requires maintainer review and a Launcher release. We cannot self-add an
   entry by changing metadata only; we need to prepare packages and contact the
   ArtCraft maintainers (issue/PR in `storytold/craft-launcher` or Discord
   `discord.gg/artcraft`).

## What ArtCraft Launcher requires from a community app

From `docs/install-sources.md`, `docs/hosted-catalog.md`, `docs/releasing.md`
and `crates/core/src/catalog.rs`:

- **Own public GitHub repository** (not under `storytold/*`); releases are read
  from `https://github.com/<owner>/<repo>/releases`. ElectricCraft is at
  `TurboSosiska304/ElectricCraft`.
- **`SHA256SUMS.txt` in every GitHub Release.** The launcher verifies every
  download against it, community apps included. Our release workflow generates
  and publishes it for every `v*` tag.
- **Supported installers per platform.** ArtCraft Launcher installs official or
  approved community packages such as MSI on Windows, `.deb`/`.rpm`/AppImage/
  Flatpak/tar.gz on Linux, and DMG on macOS when a Developer ID signature is
  registered:
  - Windows — MSI; the launcher records publisher `TurboSosiska304`
    (`msi_publisher`) and verifies the checksum;
  - Linux — `.deb` and `.rpm` (plus portable `.tar.gz`);
  - macOS — DMG must be signed with the team in `CraftApp::mac_team`. If
    `mac_team = None` (as with MailCraft and NoteCraft), the launcher does **not
    install** the app on macOS; it can only open a copy the user installed
    manually and links to releases. We intentionally use `mac_team = None`
    (**open-only**) until an Apple Developer ID certificate is available.
- **App icon and listing assets** — PNG up to 512×512 and 256 KiB, screenshots,
  description, publisher, category, bundle id, optional website. ElectricCraft's
  listing metadata is in [`../artcraft/listing.json`](../artcraft/listing.json);
  proposed Launcher values are in
  [`../artcraft/launcher-entry.toml`](../artcraft/launcher-entry.toml).
- **Review and Launcher release.** A maintainer adds the `CraftApp` entry to
  the Launcher suite; the hosted signed catalog then includes it. Identity
  fields (repo, bundle id, publisher, macOS team) are fixed after onboarding.

## Current ElectricCraft release assets

Starting from the installer-enabled release (`v0.0.2`), each `v*` Release has:

| Platform | Assets |
|---|---|
| Linux x86_64 | `ElectricCraft-<ver>-linux-x86_64.tar.gz`, `.deb`, `.rpm` |
| Windows x86_64 | `ElectricCraft-<ver>-windows-x64-portable.zip`, `.msi` |
| macOS universal | `ElectricCraft-<ver>-macos-universal.tar.gz`, `.dmg` (open-only, ad-hoc signed) |
| All | `SHA256SUMS.txt` |

Details:

- Linux `.deb`/`.rpm` install `/usr/bin/electriccraft`, `/usr/bin/ec`, desktop
  entry, 512×512 icon and docs/samples.
- Windows `.msi` is a per-user installer into
  `%LOCALAPPDATA%\Programs\ElectricCraft` with Start-menu/desktop shortcuts,
  `ec.exe`, README, LICENSE and samples. It is not Authenticode-signed; publisher
  metadata is `TurboSosiska304`.
- macOS `.dmg` contains a universal `ElectricCraft.app` with `Info.plist`, icon,
  ad-hoc signature and Applications shortcut. It is **not Developer ID signed or
  notarized**; users open it manually (right-click → Open). `mac_team = None` in
  `launcher-entry.toml` marks it open-only.
- `SHA256SUMS.txt` covers all seven files.
- Asset filenames follow the Launcher's `parse_asset_name` rules: Windows uses
  the `windows-x64` token and the portable archive suffix
  `-portable.zip` (`ElectricCraft-<ver>-windows-x64.msi` /
  `ElectricCraft-<ver>-windows-x64-portable.zip`), so both MSI and portable
  packages are recognised.

## Icon proposals

Four 512×512 icon concepts are in
[`../assets/icons/proposals/`](../assets/icons/proposals/README.md) with a
contact sheet `preview.png`:

- **A — Circuit Bolt**: deep-blue/cyan rounded square, white lightning bolt
  and circuit traces.
- **B — Chip & Bolt**: indigo/cyan chip outline with yellow bolt.
- **C — Terminal E**: PCB-trace letter E with terminals and an orange/amber
  spark.
- **D — Signal Probe** (selected packaging default): oscilloscope grid,
  square pulse flowing directly into a sine half-wave with no baseline gap
  (together forming a stylized E), red/blue probe dots.

Selected default assets used by installers and Launcher metadata:
`assets/icons/electriccraft.png` (512×512), `assets/icons/electriccraft-1024.png`
(for `.icns`) and `assets/icons/electriccraft.ico` (Windows shortcuts/MSI).
Replacing them with another proposal requires only re-running packaging.

## Submission metadata

Ready-to-use files:

- [`../artcraft/listing.json`](../artcraft/listing.json) — name, summary,
  description, category `developer-tools`, version, license, publisher, URLs,
  platforms, tags, icon, screenshots, installer names, `mac_team: null`,
  `open_only: true`.
- [`../artcraft/launcher-entry.toml`](../artcraft/launcher-entry.toml) —
  proposed `CraftApp` fields (`kind = "community"`, repo, bundle id, colors,
  `mac_team = ""` / open-only).
- [`../artcraft/SUBMISSION.md`](../artcraft/SUBMISSION.md) and
  [`../artcraft/SUBMISSION_ru.md`](../artcraft/SUBMISSION_ru.md) — copy-paste
  submission texts and step-by-step instructions.
- [`../scripts/check-artcraft.py`](../scripts/check-artcraft.py) — validates the
  listing version/asset names, icon/screenshot limits, required publisher and
  license fields, and the open-only macOS flags; runs in CI.

## Recommended plan

1. Open the latest `v*` release and verify `SHA256SUMS.txt`, Linux `.deb`/`.rpm`,
   Windows `.msi`, macOS open-only `.dmg` and the chosen application icon.
2. Sign in at `https://craft.ing/submit`, choose GitHub import / "List a project"
   and submit using the fields from `artcraft/listing.json` (source, license,
   icon, screenshots, tags, description). This creates a Crafting Hub listing,
   not automatic Launcher installation.
3. For Launcher onboarding, open an issue/discussion or PR in
   `storytold/craft-launcher` (or ask in Discord) with the repository, releases,
   `SHA256SUMS.txt`, the proposed `CraftApp` entry and the explicit note that
   macOS is open-only (`mac_team = None`). Optionally propose an addition to the
   "Third-Party Apps" section of `storytold/craft-wiki`.
4. In the future, if an Apple Developer ID becomes available, sign/notarize the
   macOS app and update `mac_team` + metadata; then macOS installation can be
   enabled in the Launcher.

## Links

- Crafting Hub submit page: https://craft.ing/submit
- ArtCraft: https://getartcraft.com/
- ArtCraft Launcher: https://github.com/storytold/craft-launcher
- Source and signed catalog rules: `docs/install-sources.md`,
  `docs/hosted-catalog.md` in `storytold/craft-launcher`
- Craft Apps wiki: https://github.com/storytold/craft-wiki
- ArtCraft Discord: https://discord.gg/artcraft
