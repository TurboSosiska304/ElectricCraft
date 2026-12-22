# ElectricCraft

[![CI](https://github.com/TurboSosiska304/ElectricCraft/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/TurboSosiska304/ElectricCraft/actions/workflows/ci.yml)
[![Release](https://github.com/TurboSosiska304/ElectricCraft/actions/workflows/release.yml/badge.svg)](https://github.com/TurboSosiska304/ElectricCraft/actions/workflows/release.yml)

A native Rust application in the spirit of the Craft Apps: a schematic editor,
mixed-mode circuit simulator and virtual instruments that opens legacy
**Electronics Workbench 5.12** (`.ewb`) files.

> EWB 5.12 is the classic schematic and circuit simulation suite from
> Interactive Image Technologies (predecessor of Multisim). ElectricCraft is an
> independent project and is not affiliated with or endorsed by the owners of
> Electronics Workbench / Multisim.

**Status:** early pre-release version `0.0.7`. The application, CLI and
especially the experimental MCP (agent) mode are under active development:
stability, full EWB 5.12 coverage and API/format compatibility are not yet
guaranteed.

Author: **TurboSosiska304** · License: **MPL-2.0** ([`LICENSE`](LICENSE)).
Russian documentation: [`README_ru.md`](README_ru.md), [`TESTING_ru.md`](TESTING_ru.md),
[`AGENTS_ru.md`](AGENTS_ru.md), [`docs/BUILDING_ru.md`](docs/BUILDING_ru.md),
[`docs/ARTCRAFT_ru.md`](docs/ARTCRAFT_ru.md), [`docs/ROADMAP_ru.md`](docs/ROADMAP_ru.md),
[`docs/format-notes_ru.md`](docs/format-notes_ru.md), [`CHANGELOG_ru.md`](CHANGELOG_ru.md).

![ElectricCraft showing ua741.ewb](docs/screenshots/ua741.png)

555-1 in EWB style and a lab schematic with the Word Generator / Logic Analyzer windows:

![ElectricCraft: 555 in EWB style](docs/screenshots/555-ewb-style.png)
![ElectricCraft: Word Generator and Logic Analyzer](docs/screenshots/lab4-instruments.png)

STEPDRV.EWB in **GOST** style (`Settings → GOST (ГОСТ)`, unified-size elements):

![ElectricCraft: STEPDRV in GOST style](docs/screenshots/gost-stepdrv.png)

Lab 3 (`lr3_v26.ewb`): `HA`/`FA` blocks and a carry chain with all wires connected:

![ElectricCraft: Lab 3 variant 26](docs/screenshots/lr3-v26.png)

ProbeR indicators light only on logic-1 channels:

![ElectricCraft: ProbeR indicators](docs/screenshots/indicator-probes.png)

Lab 1 variant 8 (`varik8_with_otricanie.ewb`): the Word Generator shows its word
buffer (`0000..0009`, then `0000`), Burst runs `0000..03E7`, and the Logic
Analyzer records waveforms:

![ElectricCraft: Lab 1 variant 8](docs/screenshots/lab1-variant8.png)

Next-wave symbols (21 elements, verified against original EWB 5.12):
ADC/DAC/seven-segment displays (`adc-dac2.ewb`), the `74151` multiplexer and an
alarm circuit with relay, time-delay switch, transformer and bulb (`faltalrm.ewb`):

![ElectricCraft: ADC/DAC and Seg7D](docs/screenshots/adc-dac-ewb.png)
![ElectricCraft: 74151](docs/screenshots/74151-ewb.png)
![ElectricCraft: faltalrm — relay, timer, transformer, bulb](docs/screenshots/faltalrm-ewb.png)

Wave 3: N-JFET + CCVS (`fet_curv.ewb`) and AM source (`amdetect.ewb`):

![ElectricCraft: N-JFET and CCVS](docs/screenshots/fet-curv-ccvs.png)
![ElectricCraft: AM source](docs/screenshots/amdetect-ewb.png)

See [`TESTING.md`](TESTING.md) for the manual testing checklist.

## Features

**Format and parser**

- Decodes all three EWB `.ewb` container modes: `EncryptionType 0` (plain text),
  `1` (reverse + rolling XOR keyed from `WEWB32.EXE`) and `2` (ASCII pairs,
  1024-byte blocks, PKWARE DCL literal/LZ, XOR CRC-32).
- Lossless `Project_5_1` / `Project` tree parsing and byte-identical round-trip
  serialization; unknown fields and blocks are preserved verbatim.
- Extracts `Comp`, `Instrument`, `ExtComp` and `wire` elements (routes, colors,
  node IDs, scale factors), including `MacroIcon` elements without shifting wire
  indices.
- Recovers pin geometry for the 40 built-in `PartNum` parts and library
  `ANALOG:*` / `DIGITAL:*` / `CHIP:*` blocks; the corpus has 0 unresolved wire
  endpoints across 37 lab and 99 EWB512 schematics.
- Native `.ecsch` JSON project format (`electriccraft-schematic` v1) and export
  back to `.ewb` (fresh `Project_5_1`, EncryptionType 2, valid XOR CRC-32).
- Component catalog with engineering notation (`3.3 kΩ`, `0.01 µF`, `5 V`).

**Editor and UI**

- Dark egui/wgpu/eframe interface with a compact two-row toolbar; palette group
  dropdown; symbol preview tooltip on palette hover; drag-and-drop placement
  onto the sheet; collapsible and resizable Browser sidebar; pan/zoom; fit and
  center commands.
- Placement with ghost preview, `R` rotation, auto-numbering (`R1`, `C1`, `V1`,
  …); move components by mouse or arrow keys; rotate; delete; undo/redo
  (`Ctrl+Z` / `Ctrl+Y`); component properties (Reference, Label, Model, value
  and engineering units).
- **Multi-selection and clipboard**: Shift+click toggles items, dragging on an
  empty sheet draws a rubber-band selection (Shift adds), `Ctrl+A` selects all;
  dragging a selected component moves the whole group, `R` rotates, arrow keys
  nudge and `Delete` removes the selection. `Ctrl+C`, `Ctrl+V` (successive
  pastes offset by 40 units, fresh reference designators) and `Ctrl+D` copy,
  paste and duplicate the whole selection; internal wires and both endpoint
  components of a copied wire are included and remapped.
- **Unsaved-changes guard** asks Save / Discard / Cancel on New, Open, drop and
  window close; the start screen lists recently opened files (kept in settings).
- **File manager dialogs** (Open and Save/Export): Places sidebar (Home,
  Desktop/Documents/Downloads, working folder, start folder, root/drives),
  Back/Forward/Up history, breadcrumb path, editable path with Enter/Go,
  sortable Name/Size/Modified/Type columns, live name filter, All files and
  Hidden toggles, keyboard Up/Down/Enter, single-click selection, double-click
  to open folders/files, **New folder**, overwrite confirmation and a target
  path preview. Clicking a file in the save dialog fills its name with the
  current format extension.
- Wire routing with orthogonal auto-route, re-routing when components move or
  rotate, and manual segment dragging to reroute/space parallel wires.
- **Press-and-hold wiring**: in the `Wire` tool or combined `Select` mode, press
  and hold on a pin, drag to the second pin and release to create a wire; the
  classic click pin → click pin flow also works.
- **Dynamic logic gates**: the Digital palette carries one element per type
  (`Not`, `AND`, `NAND`, `OR`, `NOR`, `XOR`, `XNOR`, …). Hovering `Wire` over a
  gate body shows the ghost of the next input; click it, or drag a wire and drop
  it on the body, to grow the gate (`AND → AND3 → AND4…`, at most 10 inputs)
  while pin numbers are renumbered and the attached wires are kept.
- **Non-destructive wire detaching**: selected wires show endpoint handles.
  Drag a handle off its pin to detach an end while keeping the wire; drag a free
  end onto another pin to reattach it. `Alt`+drag works on any wire endpoint
  without selecting the wire first. Right-click a wire for
  "Detach from …", "Detach both ends" and "Delete wire". Detached wires are
  preserved in `.ecsch`, are ignored by nets/simulation and are omitted from
  `.ewb` export.
- **Delete with keep-wires**: `Shift+Delete` (or `Shift` + Delete button) removes
  a component while leaving its wires as detached wires at the old pin
  coordinates; normal `Delete` removes the component and its wires.
- **Control modes** in Settings: `Separate` (classic: Select moves/reroutes,
  Wire connects) or `Combined` (in Select, drag component bodies, click
  pin → pin for wires, and drag wire segments without switching tools).
- **Power switch** in the top-right corner (`⏻ ON/OFF`): `ON` activates the
  schematic and runs the selected simulation mode (purely digital sheets switch
  to `Digital` automatically); `OFF` stops simulation and clears results and lit
  probes/Logic Analyzer outputs.
- **Settings** (`Settings` / `Ctrl+,`): language `English` / `Русский`, theme (`Dark` / classic `Win98`), control
  mode, symbol style `EWB / non-GOST` or `GOST (ГОСТ)`, drafting grid, snap,
  grid step (5/10/20/25/50), mouse-wheel zoom, fit on open, auto-open
  instrument windows, status bar and optional delete confirmation. Applied
  instantly and saved to JSON config
  (`$XDG_CONFIG_HOME/electriccraft/settings.json` or
  `~/.config/electriccraft/settings.json`; override with `EC_CONFIG`, plus
  `EC_LANG=ru|en` and `EC_GOST=1` for testing).
- Wire colors: double-click a wire to pick from 10 basic colors or an arbitrary
  RGB custom color (stored in `.ecsch`; `.ewb` keeps the palette index).
- **In-app updates**: the **Update** toolbar button checks the latest GitHub release in a background thread, verifies the downloaded archive against the release `SHA256SUMS.txt`, extracts the matching platform archive, replaces `electriccraft`/`ec` (with a user-writable fallback directory when needed), and offers **Restart now** to launch the updated version. Unsaved changes block restart until saved/discarded.
- **Canvas navigation**: hold the right mouse button and drag to pan the sheet
  (middle mouse and Space+drag also work); mouse wheel zooms toward the cursor.
- **DPI-aware layout**: native and floating windows fit the monitor's logical
  size, resize grips scale for 100–300% displays, and Save/settings paths work
  natively on Linux, macOS and Windows (atomic overwrite with Windows fallback).
- **Interactive instrument windows**: compact dark, draggable and resizable Word
  Generator, Logic Analyzer, Function Generator, MultiMeter and Oscilloscope
  (edge/corner and painted bottom-right grip; double-click the symbol to open).
  - Word Generator: full 16-bit word buffer, inline double-click word editing
    (`10` → `0010`, `ABC` → `0ABC`), Address/Initial/Final/Frequency fields,
    Step/Burst/Cycle/Breakpoint, clickable LEDs/Binary/ASCII, pattern presets
    (Clear, Up/Down, Shift), 16 output bits.
  - Logic Analyzer: only wired channels are captured and drawn (no flat
    unconnected channels, no T1/T2/TRG plot labels, no full-height T2 stripe);
    draggable T1/T2 cursors, time/channel word readout, editable Clocks per
    division, Clock/Trigger/Qualifier setup, Run/Reset/Stop, Scrollbar toggle.
  - Function Generator: sine / square / triangle, amplitude, frequency and DC
    offset; COM is the centre pin, + right, − left; values live-update the
    schematic and are saved in `.ecsch`.
  - MultiMeter: DC/AC RMS voltage, DC current (ideal ammeter branch) and DC
    resistance (independent sources zeroed, 1 A test current); switch modes or
    press Measure.
  - Oscilloscope: four input channels with scale/trigger selection, rising or
    falling edge trigger, dt/tstop capture and hover cursor readout of time and
    channel voltages.

**Symbols verified against original EWB 5.12**

- Instruments use the real EWB part-number mapping: `2` Function Generator,
  `3` MultiMeter, `4` Oscilloscope, `5` Bode Plotter, `6` Word Generator,
  `7` Logic Analyzer, `8` Logic Converter — silver bodies with screens/panels and
  open terminal circles.
- Logic/analog building blocks: compact EWB `AND/NAND` D-shapes, `OR/NOR/XOR/XNOR`
  shields, `NOT/BUF` triangles; GOST rectangular `&/1/≥1/=1` counterparts;
  `HA`/`FA` 40×50 blocks with `A/B/Ci/Co/Σ`; `JK/JK3/DN/D` flip-flops with clock
  bubble/triangle, async inversion bubbles and `J/K/Q/Q'` labels;
  `ProbeR` red, `Probe` green, `ProbeB` blue.
- Library blocks: `AD` (ADC), `DA`/`VDA` (DAC pentagon), `Seg7D`, `Mono`
  (`MONOSTABLE`), `CHIP:74151`, `7493`, `74181`, `count`; `ANALOG:pot` with
  exact `[C]/100 Ohm /40%`-style labels, custom/legacy label line and
  percent-positioned wiper; `ANALOG:fwb`, `poly`, `mult`, `beeper`, `polcap`,
  `diac`, `triac`, `scr`, `am`, `bar`, `dbar`, `varl`, `lotra`, `trans`.
- Wave 4 library cells: `DIGITAL:Vdd`, `DIGITAL:Pull`, `DIGITAL:Tri`,
  `DIGITAL:Schmitt`, `DIGITAL:RS`, `DIGITAL:Seg7` (raw 7-segment display),
  `DIGITAL:Table` (4×4 lookup table); `ANALOG:sinewave`, `triwave`, `sqrwave`,
  `fm`, `fsk`, `pwl` waveform sources, `varc` variable capacitor, `cryst`
  crystal and `analogsw` analog switch, all with rotatable pin tables.
- Built-ins: ground glyph, EWB NPN/PNP BJT geometry and arrows, op-amp triangle
  and `−/+` signs, AC source, two-cell battery, diode/zener/LED filled glyphs,
  A/V meters, bulb with filament and `W/V` label order, SPDT switch contacts and
  hotkey labels, time-delay switch, transformer, relay, JFETs `22/23`, MOSFETs
  `24..=31` (3- and 4-terminal, depletion/enhancement, N/P), `35` CCVS with
  `1 Ohm` label, and Wave 4 controlled sources/switches: `32` VCVS, `33` CCCS,
  `34` VCCS, `36` VCS and `37` CCS, all with 4-terminal rotatable pin tables.
  Blue labels use EWB `rgb(127,127,255)`.

**Simulator**

- Rust MNA solver: DC operating point and transient analysis (backward Euler +
  Newton, pn-junction limiting). Supports resistors, capacitors, inductors,
  batteries/DC sources, sinusoidal AC voltage/current sources, diodes, LEDs,
  zeners, NPN/PNP BJTs (Ebers-Moll), ideal op-amps, lamps, fuses, voltmeters,
  ammeters and switches.
- Digital logic: NOT/BUF, AND/NAND/OR/NOR/XOR/XNOR (2–16 inputs), half/full
  adders `HA`/`FA`, `ProbeR`/`ProbeB`/`Volt`, Logic Analyzer wired channels,
  Word Generator inputs, connectors as shared nodes, and SPDT switches whose
  `status` selects throw 1/2 (also toggled from Simulate or their hotkey).
- Simulate panel: DC / Transient / Digital modes, `dt`, `tstop`, UIC, switch
  and input checkboxes, node voltages, meters, transient trace plot and digital
  signal table.

## Quick start

```bash
# run with a schematic
cargo run -p ec-app -- ../EWB512/CIRCUITS/555-1.ewb

# run without a file (start screen with bundled samples)
cargo run -p ec-app

# verify the EWB corpus
cargo run -p ec-cli -- check ../EWB512
cargo run -p ec-cli -- check ../labs_for_tests

# CLI: help, simulation, experimental MCP
cargo run -p ec-cli -- --help
cargo run -p ec-cli -- sim samples/divider.ecsch --mode dc
cargo run -p ec-cli -- mcp

# tests
cargo test --locked

# release build
cargo build --release --locked
```

Prebuilt release binaries are in `dist/` for Linux x86_64:

- `dist/electriccraft` — desktop application;
- `dist/ec` — command-line tools;
- `./run-electriccraft.sh <file>` launches the `dist` build from anywhere.

GitHub Releases also ship Linux `.deb`/`.rpm` and `.tar.gz`, Windows `.msi` and
`.zip`, and macOS `.dmg`/`.tar.gz` (universal, open-only/unsigned), plus
`SHA256SUMS.txt`. See [`docs/BUILDING.md`](docs/BUILDING.md) for build,
packaging and release details.

### Controls

| Action | How |
|---|---|
| Open `.ewb` / `.ecsch` | **Open**, `O`, drag & drop |
| Save project | **Save**, `Ctrl+S` (for `.ewb` a save dialog opens to save as `.ecsch`) |
| Save as / export | `Ctrl+Shift+S` — `.ecsch`, **Export .ewb** or `Ctrl+E` — `.ewb` |
| Place component | click palette chip → click sheet; `R` rotates ghost; `Esc` / right-click exits |
| Select | **Select**, click component or wire (or a row in Browser); Shift+click adds/toggles; drag on empty sheet = marquee (Shift adds); `Ctrl+A` = select all |
| Move | drag component (10-unit grid) or arrow keys |
| Rotate | `R` or **Rotate** |
| Delete | `Delete` / `Backspace` or **Delete** |
| Delete component, keep wires | `Shift+Delete` or `Shift` + **Delete** — wires stay detached |
| Draw wire | **Wire** or `W` → click pin → click second pin **or** press-hold on pin, drag to second pin and release (also works from `Select` in Combined mode) |
| Detach wire end | Select → click wire (endpoint circles appear) → drag circle off pin; or `Alt`+drag any wire end; or right-click wire → "Detach from …" |
| Reattach free wire end | drag free end onto a pin |
| Create wire / reattach | release a dragged wire end on a target pin |
| Reroute wire segment | Select → drag a wire segment perpendicular to its direction (10-unit step) |
| Wire color | double-click wire (Select) → 10 basics or **Custom color** (any RGB) |
| Undo / Redo | `Ctrl+Z` / `Ctrl+Y` (or `Ctrl+Shift+Z`) |
| Copy / Paste / Duplicate | `Ctrl+C` / `Ctrl+V` / `Ctrl+D` (also toolbar buttons; applies to the whole selection) |
| Circuit power | `⏻ ON/OFF` switch in the top-right corner |
| Simulate | **ON** power switch or **Simulate** button → mode → **Run simulation** |
| Control mode | **Settings** → `Separate` or `Combined` |
| Zoom / pan | mouse wheel (toward cursor) / middle mouse or Space+drag on empty sheet |
| Fit / center | **Fit** / `F`, **Center** |
| Grid / browser | `G` / `B` |
| Settings | **Settings** or `Ctrl+,` |
| Close mode / dialog | `Esc` |

### Settings and language

![ElectricCraft Settings dialog in Russian](docs/screenshots/settings-ru.png)

The Settings button (`Ctrl+,`) opens the preferences window. Language
(`English` / `Русский`), control mode (`Separate` / `Combined`), symbol style
(`EWB / non-GOST` / `GOST (ГОСТ)`), grid, grid snap, grid step, wheel zoom,
fit-on-open, auto-open instruments, status bar and delete confirmation are
applied immediately without restarting. Language covers the workbench chrome, browser, start screen,
tooltips/status, Settings, Help, file/save/properties/simulation dialogs; the
technical instrument windows keep EWB labels. Settings persist atomically in
the platform config directory: Linux `$XDG_CONFIG_HOME/electriccraft/settings.json`
(fallback `~/.config/electriccraft/settings.json`), macOS
`~/Library/Application Support/electriccraft/settings.json`, Windows
`%APPDATA%\electriccraft\settings.json` (legacy `~/.config` files are read as
a migration fallback; override with `EC_CONFIG`). Restore defaults keeps the
recent-files list.

Project saves are atomic (temporary file + fsync + rename) for `.ecsch`, `.ewb`
exports, CLI conversions and CSV output; `.ecsch` accepts a UTF-8 BOM from
Windows editors. Save dialogs reject Windows/macOS/Linux-invalid names
(`< > : " | ? *`, control characters, trailing space/dot, reserved device names
such as `CON`/`NUL`/`COM1`). The window icon is embedded from
`assets/icons/electriccraft.png`.

## CLI

```text
ec info   <file>        container/project info, CRC, roundtrip and schematic summary
ec dump   <file.ewb>     print decoded Project_5_1 tree
ec decode <file.ewb> -o doc.txt
ec encode doc.txt -o out.ewb [--encryption-type 2]
ec nets   <file>         list connected nets (union-find over wires)
ec json   <file>         schematic model as JSON
ec check  <dir> [-v]     recursively verify every .ewb
ec convert <in> -o <out> convert .ewb ⇄ .ecsch (or rebuild .ewb)
ec sim <file> --mode dc|tran|digital [--dt 1e-4 --tstop 0.01 --uic]
                                 [--close S1] [--input 0.0=1] [--csv out.csv]
ec parts                 built-in component catalog
ec mcp                   experimental MCP server over stdio (preview)
```

### CLI and MCP (experimental)

The `ec` CLI covers `info`, `dump`, `decode`, `encode`, `nets`, `json`, `pins`,
`check`, `convert`, `sim` and `parts`. `info`, `nets`, `json`, `pins`, `convert`
and `sim` accept both `.ewb` and `.ecsch`; output files and CSV are written
atomically. It is an early interface: arguments, output and error codes may
change.

`ec mcp` starts an **experimental** Model Context Protocol server (JSON-RPC 2.0,
newline-delimited JSON over stdio) for agent integrations. Tools run in-process
against the same `ops` library as the CLI (no child `ec` process is spawned per
call), and `ec_info`/`ec_nets`/`ec_json`/`ec_pins`/`ec_convert`/`ec_sim` accept
both `.ewb` and `.ecsch`. Protocol and tool surface are unstable previews and
should not be relied on as the only way to control schematics without checking
results.

Tools: `ec_info`, `ec_nets`, `ec_json`, `ec_pins`, `ec_parts`, `ec_check`,
`ec_convert`, `ec_sim`, `ec_version`. Example:

```bash
printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}' \
  '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' \
  '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"ec_sim","arguments":{"file":"samples/divider.ecsch","mode":"dc"}}}' \
  | dist/ec mcp
```

The server returns standard JSON-RPC `result`/`error` (validating the JSON-RPC
2.0 envelope and argument types, and negotiating a supported MCP protocol
revision); unknown tools return `-32602`, tool failures come back with
`isError: true` and text content. It opens no network port.

## Build, CI/CD and releases

Builds cover **Linux x86_64**, **Windows x86_64** and **macOS universal**
(Apple Silicon + Intel). Details and dependencies are in
[`docs/BUILDING.md`](docs/BUILDING.md).

- `.github/workflows/ci.yml` — tests, release builds and CLI smoke tests on
  Ubuntu/Windows/macOS plus all-target cross-checks for Windows and both macOS
  targets from Linux.
- `.github/workflows/release.yml` — on `v*` tags (or manually) builds:
  - Linux x86_64: `.tar.gz`, `.deb`, `.rpm`;
  - Windows x86_64: `.zip`, `.msi`;
  - macOS universal: `.tar.gz`, `.dmg` (open-only: ad-hoc signed, not
    Developer ID signed/notarized);
  - generates `SHA256SUMS.txt`, verifies assets/archives with
    `scripts/verify-release.py` and publishes a GitHub Release.
- Local packaging:
  - `python3 scripts/package.py --platform linux-x86_64 --bin-dir target/release`
  - `scripts/package-linux.sh target/release` (requires `nfpm`)
  - `pwsh scripts/package-windows.ps1 -BinDir target\x86_64-pc-windows-msvc\release` (WiX v3 on Windows)
  - `scripts/package-macos.sh dist/macos-universal-bin` (macOS, open-only DMG)
  - `python3 scripts/gen-package-manifests.py --sums SHA256SUMS.txt --out dist/manifests` — generates AUR `PKGBUILD`/`.SRCINFO`, Homebrew Cask, winget and Scoop manifests from release checksums; the release workflow uploads them as the `ElectricCraft-manifests-v<ver>` artifact.
- Branches: `main` is stable, `dev` is the integration branch.

Listing metadata, icon proposals and the ArtCraft community-app checklist are in
[`artcraft/`](artcraft/README.md), [`assets/icons/proposals/`](assets/icons/proposals/README.md)
and [`docs/ARTCRAFT.md`](docs/ARTCRAFT.md).

## Architecture

```text
crates/
  ec-core/   schematic model (Component, Wire, Point, Schematic), EWB catalog,
             pin geometry, engineering formatting, net extraction, .ecsch
  ec-ewb/    .ewb container (header, type 0/1/2, DCL, CRC), Project_5_1 tree,
             conversion to/from ec-core
  ec-sim/    netlist extraction, MNA DC/transient solver, non-linear elements,
             digital logic, tests
  ec-cli/    `ec` binary (import/export, corpus check, simulation, experimental MCP)
  ec-app/    `electriccraft` desktop app (eframe/egui/wgpu), symbol rendering,
             palette, browser, dialogs, editing tools, undo/redo, simulation
             panel, instruments, settings/localisation
samples/     starter .ecsch projects
docs/        format notes, build/ArtCraft docs, screenshots
artcraft/    Crafting Hub / Launcher listing metadata and submission notes
assets/      app icon candidates and selected default icon
installer/   Linux desktop entry, Windows WiX source, macOS Info.plist
scripts/     release packaging helpers
dist/        built release binaries
```

## Roadmap / known limitations

The release plan for `0.1.0` (simulator coverage, instruments, editor polish,
AUR/Homebrew/winget packaging, ArtCraft submission and release criteria) is in
[`docs/ROADMAP.md`](docs/ROADMAP.md). Current known limitations:

- **Simulator**: `ANALOG:*` macro blocks (555, op-amp macromodels), MOSFET/JFET
  models, controlled sources and sequential digital cells (`DIGITAL:DN`,
  `JK`/`JK3`, counters) are not simulated yet and produce warnings; `HA`/`FA`
  combinational adders are simulated.
- **Instruments**: Word Generator, Logic Analyzer, Function Generator,
  MultiMeter and Oscilloscope have working windows; Bode Plotter is still drawn
  as an EWB symbol only. The oscilloscope captures transient node voltages and
  the multimeter supports DC/AC RMS V, DC current and DC resistance; AC analysis
  sweeps are not implemented yet.
- **EWB export**: generates a valid CRC-checked `Project_5_1` container that
  re-opens in ElectricCraft; automated verification in original EWB 5.12 under
  Wine is not yet in CI. Detached wire ends are kept only in `.ecsch` and are
  omitted from `.ewb` export; custom wire colors fall back to the palette index.
- **Packages**: Windows is an unsigned per-user MSI/zip, macOS is an unsigned
  open-only universal DMG/tar.gz (no Developer ID/notarization), Linux ships
  `.deb`/`.rpm`/`.tar.gz`. macOS installation through ArtCraft Launcher requires
  a Developer ID in the future; currently open-only.
- **Long tail**: remaining uncommon `CHIP:*` / `ANALOG:*` macros (timers,
  filters, PLL, etc.) still use the generic white-box fallback and simulation is
  analog-only for a subset of cells. Controlled sources/switches `32..37` and
  the Wave 4 library cells have symbols and pin geometry, but some are not yet
  simulated beyond the generic/controlled-source solver warnings.
- **MCP/CLI**: experimental previews, no stability guarantees.
- **UI details**: file dialogs are a custom dark file manager (places,
  breadcrumbs, sorting, filtering, keyboard navigation, New folder, overwrite
  confirmation); drag & drop onto the main window also works.

## Author and license

Author: **TurboSosiska304** (`cirillaizvengerberga@proton.me`).
License: **Mozilla Public License 2.0 (MPL-2.0)**, Copyright (c) 2026
TurboSosiska304 — full text in [`LICENSE`](LICENSE).

The `.ewb` format was recovered by reverse engineering for compatibility; no
Electronics Workbench code or binaries are included. EWB 5.12 and Multisim are
trademarks of their respective owners; ElectricCraft is not affiliated with them.
