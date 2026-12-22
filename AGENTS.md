# AGENTS.md — notes for developers and coding agents

Project: **ElectricCraft** — a native Rust application (eframe/egui/wgpu) for
viewing and editing electrical schematics, compatible with Electronics
Workbench 5.12 (`.ewb`) files, with its own `.ecsch` format, a mixed-mode
simulator and virtual instruments.

Author and copyright holder: **TurboSosiska304**.
License: **MPL-2.0** (see `LICENSE`).
Russian version: [`AGENTS_ru.md`](AGENTS_ru.md).

## Status

Early pre-release `0.0.7`. This is not a stable release: `.ecsch`, UI behavior,
CLI and the experimental MCP server may change without backward compatibility.
Do not promise users stability or complete EWB 5.12 support.

## Quick commands

```bash
cargo test --locked                 # all workspace tests
cargo build --release --locked      # release build
cargo run -p ec-app -- <file>       # launch GUI with .ewb / .ecsch
cargo run -p ec-cli -- --help       # CLI
dist/ec check <dir> -v              # verify an .ewb corpus
dist/ec mcp                         # experimental MCP over stdio (preview)
./run-electriccraft.sh <file>       # launch from dist/
```

Release binaries live in `dist/electriccraft` and `dist/ec`. If an old binary is
running, replace files atomically: copy to `.new`, then `mv -f`.

## Layout

```text
crates/
  ec-core/  schematic model, component catalog, pin geometry, value formatting,
            .ecsch project format, net extraction
  ec-ewb/   .ewb container (EncryptionType 0/1/2, PKWARE DCL, CRC-32),
            Project_5_1 tree and conversion to/from the model
  ec-sim/   MNA DC/transient solver, non-linear elements, digital logic
  ec-cli/   `ec` binary: import/export, corpus checks, simulation, MCP
  ec-app/   `electriccraft` binary: egui UI, symbol rendering, editor,
            Word Generator / Logic Analyzer windows, settings/localisation
samples/    starter .ecsch schematics
docs/       format notes, build/ArtCraft docs and screenshots
artcraft/   Crafting Hub / ArtCraft Launcher listing metadata
assets/     icon proposals and selected default app icon
installer/  Linux desktop entry, Windows WiX source, macOS Info.plist
scripts/    release packaging helpers
dist/       built release binaries
```

## Development rules

- Run `cargo test --locked` first; make changes in small verifiable steps.
- Do not break byte-exact `.ewb` document round-tripping: corpus tests must stay
  green. Unknown fields in `Project_5_1` are preserved.
- Symbols and pin geometry are verified against original EWB 5.12 screenshots
  (under Wine), not just corpus JSON. Open at most 1–2 EWB windows at a time and
  close Wine after capture. EWB blue labels use `rgb(127,127,255)`; bulb
  `values[0]` is power (W) and `values[1]` is rated voltage (V); switch `status`
  1/2 selects pin 1/pin 2.
- User-facing UI strings need an English/Russian pair through
  `settings::tr(lang, en, ru)`. Language, theme (Dark / Win98), control mode, symbol style, grid,
  grid step, wheel zoom, fit-on-open, auto-open instruments, status bar and
  delete confirmation are saved atomically in the platform config path:
  Linux `$XDG_CONFIG_HOME/electriccraft/settings.json` / `~/.config/...`,
  macOS `~/Library/Application Support/electriccraft/settings.json`, Windows
  `%APPDATA%\electriccraft\settings.json` (legacy `~/.config` migration
  fallback; override with `EC_CONFIG`).
- Project files and exports are written with `ec_core::project::write_atomic`
  (temp file + fsync + atomic replace, with Windows overwrite fallback); `.ecsch`
  ignores a leading UTF-8 BOM. Save filenames reject Windows/macOS/Linux-invalid
  characters, trailing space/dot and reserved Windows device names (`CON`,
  `NUL`, `COM1`, ...).
- MCP tools run in-process through `ec-cli/src/ops.rs` (do not spawn `ec` per
  tool call); `ops` is shared with the CLI so `.ewb`/`.ecsch` behavior stays
  identical.
- Settings apply immediately without restart. Control modes: `Separate`
  (Select moves/reroutes, Wire connects) and `Combined` (in Select, drag bodies
  and click pin → pin to wire). The top-right power switch `ON/OFF` activates or
  stops the schematic simulation (pure digital sheets auto-select `Digital`).
- Virtual instruments: Function Generator (`Instrument(2)`) stores its settings
  in `Component.values = [waveform(0 sine,1 square,2 triangle), amp, freq, offset]`
  (COM = pin1, + = pin2, − = pin0); MultiMeter (`Instrument(3)`) stores mode in
  `values[0]` (`0` V, `1` A, `2` Ω) and inserts an ammeter branch in current
  mode; Oscilloscope (`Instrument(4)`) uses pins 0..3 as probe channels.
  Preserve these conventions in `.ecsch` and when extending the netlist/UI.
- Selection is single primary (`App.selection`) plus `additional_selection`;
  Shift+click and rubber-band marquee fill both. Group operations (drag, copy,
  paste, duplicate, rotate, nudge, delete) must include every selected item and
  clear `additional_selection` when replacing a selection.
- Wires support press-and-hold pin-to-pin drag and non-destructive detaching
  (`free_from`/`free_to` on `Wire`), preserved in `.ecsch`, ignored by
  simulation/nets and omitted from `.ewb` export. `Shift+Delete` deletes a
  component while keeping its wires detached. The canvas pans with right-button
  drag (also middle/Space+drag). Ctrl+S saves the active `.ecsch`/`.ewb` file
  in place (EWB-style); saving/exporting to a new `.ewb` writes atomically and
  makes it the active document. `.ecsch` ignores unknown fields only at
  component/wire level: schematic-level unknown JSON fields are preserved via
  `Schematic::extra_fields`.
- The MCP server (`ec mcp`) is an experimental preview for agent integrations.
  Documentation must explicitly state its instability; do not promise stability
  or an SLA. The stdio server validates JSON-RPC 2.0 envelopes, negotiates
  supported protocol revisions, rejects unknown tools with -32602 and validates
  tool argument types instead of silently applying defaults.
- In-app updates verify downloaded archives against the release
  `SHA256SUMS.txt` before extraction; never bypass this check. Settings loaded
  from disk are sanitized (grid step, unique/bounded recent files), and legacy
  macOS/Windows `~/.config` settings are migrated to the platform config path.
- Do not commit proprietary EWB binaries, keys or extracted resources; the EWB
  test corpus lives outside the repository.
- The only author in `Cargo.toml`, `LICENSE` and new files is `TurboSosiska304`.
- Keep comments and docs purposeful; do not leave debug output.
- Primary documentation is English (`README.md`, `TESTING.md`, `AGENTS.md`,
  `docs/*.md`); keep Russian counterparts in `*_ru.md` in sync when behavior,
  packages or metadata change.

## Formats

- `.ewb` — container and `Project_5_1`/`Project` tree; Y axis is up, the
  renderer flips it through `Xf`.
- `.ecsch` — JSON `electriccraft-schematic` v1; `pins` stores explicit pin
  offsets after editing/rotation; `custom_color` is optional RGB;
  `Wire.free_from`/`free_to` store detached wire ends.
- EWB instruments: `2` Function Generator, `3` MultiMeter, `4` Oscilloscope,
  `5` Bode Plotter, `6` Word Generator, `7` Logic Analyzer.
- Probe colors: `ProbeR` red, `Probe` green, `ProbeB` blue.
- Library cells use their own 8-code rotation table; built-in JFET/MOSFET and
  CCVS symbols use the `T_index(code) + C_code` transform documented in
  `symbols.rs`.

## Release and packaging

- CI: `.github/workflows/ci.yml` (tests, release build and CLI smoke tests on
  Linux/Windows/macOS, plus cross-target `--all-targets` compile checks). CD:
  `.github/workflows/release.yml` on `v*` tags builds Linux
  `tar.gz`/`.deb`/`.rpm`, Windows `zip`/`.msi`, macOS universal `tar.gz`/`.dmg`
  (open-only, unsigned), checksums and archive contents via
  `scripts/verify-release.py`, and publishes a GitHub Release.
- Before tagging, bump `[workspace.package].version` in `Cargo.toml`, run tests,
  rebuild `dist/` binaries, update `artcraft/listing.json` asset names.
- Keep Windows release assets named `*-windows-x64.msi` and
  `*-windows-x64-portable.zip` (Launcher `parse_asset_name` tokens) and check
  `python3 scripts/check-artcraft.py`.
- macOS stays open-only (`mac_team = None` in `artcraft/launcher-entry.toml`)
  until an Apple Developer ID is available. Do not claim macOS installation via
  ArtCraft Launcher.
- See `docs/BUILDING.md` and `docs/ARTCRAFT.md` (and `_ru` versions).

## Known limitations

- Not simulated: `ANALOG:*` macro blocks (555, op-amp macromodels), MOSFET/JFET
  models, controlled sources and sequential digital cells (`DN`, `JK`,
  counters); they emit warnings. Combinational `HA`/`FA` work.
- Interactive windows exist for Word Generator, Logic Analyzer, Function
  Generator, MultiMeter and Oscilloscope; Bode Plotter is still a symbol only.
- `.ewb` export is verified by ElectricCraft itself; automated verification in
  original EWB 5.12 is not part of CI.
- Ported and EWB-verified symbols include `AD/DA/VDA`, `Seg7D`, `Mono`, `POT`,
  `FWB`, `POLY`, `MULT`, `BEEPER`, `POLCAP`, `DIAC`, `TRIAC`, `SCR`, `AM`,
  `BAR`, `DBAR`, `VARL`, `LOTRA`, `TRANS`, `CHIP:74151/7493/74181/count`,
  `Switch/Time-delay/Transformer/Relay/Diode/Zener/LED/Ampere/Voltmeter/Bulb`,
  JFET `22/23`, MOSFET `24..=31`, `35` CCVS, Wave 4 controlled sources/switches
  `32/33/34/36/37`, `DIGITAL:Vdd/Pull/Tri/Schmitt/RS/Seg7/Table` and
  `ANALOG:sinewave/triwave/sqrwave/fm/fsk/pwl/varc/cryst/analogsw`. Wave 4 pin
  tables/drawing live in `ec-core/src/wave4_{a,b,c}.rs` and
  `ec-app/src/wave4_{a,b,c}.rs`, dispatched from `catalog.rs`/`edit.rs` and
  `symbols.rs`. Remaining uncommon `CHIP:*`/`ANALOG:*` macros and some built-ins
  still use the generic fallback or need EWB verification.
- CLI/MCP interfaces are experimental previews and may change.
