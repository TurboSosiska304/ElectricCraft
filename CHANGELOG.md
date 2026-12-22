# Changelog

Russian version: [`CHANGELOG_ru.md`](CHANGELOG_ru.md).

All notable changes to ElectricCraft. The project is an early pre-release; the
`.ecsch` format, CLI and experimental MCP server may change without backward
compatibility until `0.1.0`.

## 0.0.7 — 2026-12-22

### Stability and platform hardening

- In-app updater now verifies every downloaded archive against the release
  `SHA256SUMS.txt` before extracting or replacing binaries.
- Settings loaded from disk are sanitized (grid step snapped to a supported
  choice, recent files deduplicated and capped to six); legacy macOS/Windows
  `~/.config` settings are migrated to the platform config path.
- Saving `.ecsch` projects preserves unknown schematic-level JSON fields from
  newer versions; atomic writes remain the default on Linux, macOS and Windows.
- Windows file-manager Places uses the logical-drive bitmask instead of probing
  every drive letter (avoids stalls on mapped/empty drives); UNC canonical
  paths are displayed without the `\\?\UNC\` verbatim prefix.
- MCP stdio server validates JSON-RPC 2.0 envelopes, negotiates supported
  protocol revisions, returns `-32602` for unknown tools and validates tool
  argument types instead of silently applying defaults.
- CLI `ec check` skips symlinks to avoid directory cycles; `ec sim --input`
  rejects invalid boolean values.
- Fixed Logic Analyzer scrollbar clamp panics on compressed window heights and
  made floating-window resize handles use the outer visible border; fixed
  local corpus UI tests for compact instrument layouts.

### Symbols

- Wave 4 symbol batch (21 EWB 5.12 elements): built-in controlled sources and
  switches (`32`, `33`, `34`, `36`, `37`), `DIGITAL:Vdd`, `DIGITAL:Pull`,
  `DIGITAL:Tri`, `DIGITAL:Schmitt`, `DIGITAL:RS`, `DIGITAL:Seg7`,
  `DIGITAL:Table`, and `ANALOG:sinewave`, `triwave`, `sqrwave`, `fm`, `fsk`,
  `pwl`, `varc`, `cryst`, `analogsw`. All have 8-orientation pin tables;
  Wave 4 components rotate in the editor and have symbol-aware selection
  bounds.
- In-app update installer (downloads the matching GitHub release asset,
  extracts it and replaces binaries with a user-writable fallback directory).
- Classic Win98 UI theme alongside the dark theme.
- DPI-aware window sizing and resize hit zones for high-DPI Windows/macOS
  displays; compact instrument window defaults.
- ArtCraft/Crafting Hub metadata validation script (`scripts/check-artcraft.py`,
  run in CI) checks versioned asset names, icon/screenshot limits and the
  open-only macOS flags. Windows assets are now `windows-x64.msi` and
  `windows-x64-portable.zip`, matching the ArtCraft Launcher asset parser and
  updater.

## 0.0.6 — 2026-12-22

- Visible save controls, faster file browser, and background update check.
- EWB-style `Ctrl+S` saves the active `.ecsch`/`.ewb` document in place.

## 0.0.5 — 2026-12-21

- Dynamic logic gates grow when a wire meets the gate body (up to 10 inputs);
  fixed undo when completing a wire on a grown gate input.
- macOS/Windows settings and project saving hardened (platform config paths,
  atomic writes with Windows overwrite fallback, BOM-tolerant `.ecsch`, filename
  validation); MCP tools run in-process via shared `ec-cli/src/ops.rs` and
  support `.ecsch` projects.

## 0.0.4 — 2026-12-21

- Interactive Function Generator, MultiMeter and Oscilloscope windows.
- Multi-select, rubber-band marquee, group drag/copy/duplicate/rotate/delete.
- File-manager dialogs: Places sidebar, Back/Forward/Up history, breadcrumbs,
  sortable columns, filtering, keyboard navigation, New folder, overwrite
  confirmation.
- Package-manager manifest generator (AUR, Homebrew, winget, Scoop) and release
  workflow artifact; release assets verified by `scripts/verify-release.py`.

## 0.0.3 — 2026-12-21

- Selected the merged Signal Probe (option D) app icon and regenerated Linux,
  Windows `.ico` and macOS `.icns` packaging assets.

## 0.0.2 — 2026-12-21

- Added Linux `.deb`/`.rpm`, Windows per-user `.msi`, macOS open-only `.dmg`
  installers alongside portable archives; added ArtCraft listing metadata and
  four icon proposals.

## 0.0.1 — 2026-12-20

- Initial EWB 5.12 `.ewb` parser/codec with byte-exact document round-trip,
  schematic editor, `.ecsch` project format, mixed MNA/digital simulator,
  Word Generator and Logic Analyzer windows, CLI, experimental MCP server and
  the first three EWB symbol waves.
