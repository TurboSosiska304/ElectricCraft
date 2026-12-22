# ElectricCraft — manual testing checklist

Russian version: [`TESTING_ru.md`](TESTING_ru.md).

## Running

```bash
cargo run -p ec-app -- ../EWB512/CIRCUITS/555-1.ewb
cargo run -p ec-app -- --new
cargo build --release --locked
```

## What to check, step by step

### 1. Start screen and opening files

- Start without arguments: the start screen offers **Open file…** and bundled
  samples (`samples/divider.ecsch`, `samples/rc_lowpass.ecsch`, plus corpus/lab
  samples if present).
- Open `samples/divider.ecsch` — 5 components, 6 wires, 3 nets, `CRC-32 OK`,
  `roundtrip exact`, source 10 V, two 1 kΩ resistors, ground, voltmeter.
- Drag and drop an `.ewb`/`.ecsch` onto the window; `O` opens the file dialog,
  `Esc` closes it.

### 2. Building a circuit from scratch and editing

- **New** creates an empty schematic.
- Place parts from the palette: choose a group in the dropdown, hover a chip to
  see its rendered symbol preview, click a chip then click the sheet, or drag a
  chip onto the sheet. `R` rotates the ghost; `Esc`/right-click cancels.
- Place Battery (10 V), two Resistors (1 kΩ), Ground; connect with **Wire**;
  double-click a component to edit Reference, Label, Model, value and units.
- Select/move: drag a component (10-unit grid) or use arrow keys; `R` rotates;
  `Delete` removes; `Ctrl+Z`/`Ctrl+Y` undo/redo; Browser panel rows select and
  center components; collapse/reopen Browser with `◀`/`▶`/`B`; drag its edge to
  resize.
- Copy/paste/duplicate: select a component and press `Ctrl+C`, `Ctrl+V` (R1 →
  R2/R3, pasted at +40/+40 each time), `Ctrl+D`; select a wire and copy/paste
  to duplicate both endpoint components and the wire. Undo reverts each paste.
- Multi-select and marquee: click one component, Shift+click a second; drag on
  an empty part of the sheet to enclose several components with the blue
  rectangle (Shift+drag adds to current selection); `Ctrl+A` selects everything.
  Drag a selected component — the whole group moves; `R` rotates the group,
  arrows nudge it, `Delete` removes it, copy/paste duplicates the group with its
  internal wires. Pan with the middle mouse button or Space+drag.
- File-manager dialogs (Open and Save):
  - sidebar Places jumps to Home/Desktop/Documents/Downloads, working folder,
    start folder and root/drives; Back/Forward/Up buttons and breadcrumb path
    navigate history; typing a path (absolute or relative) + Enter/Go navigates
    to a folder or selects a file; a missing path shows an error.
  - list columns Name/Size/Modified/Type sort on header click (again to
    reverse); Filter narrows by name; **All files** reveals non-schematic files
    (unsupported ones are dimmed and rejected in Open); **Hidden** shows dotfiles;
    Up/Down arrows move selection, Enter opens a folder/file, double-click opens
    a folder or chooses a file; Open stays disabled until an `.ewb`/`.ecsch` file
    is selected.
  - Save dialog: clicking a file fills the filename with the current format
    extension and shows the target path; `New folder` creates a unique folder
    in the current directory; saving/exporting over an existing file first shows
    an amber warning and requires clicking **Overwrite**.
- Unsaved guard and recent files: modify a schematic → New/Open or close the
  window asks Save / Discard / Cancel (Esc cancels); after saving or opening a
  file it appears on the start screen under recent files.
- Wire hover on a gate body shows a ghost input; click it, or drop a dragged
  wire on the body, to add an input (`AND → AND3 → AND4…`, up to 10 inputs) and
  renumber pins while keeping wires.
- Double-click a wire → color palette: 10 basic colors + Custom color picker
  (HSV/HEX), Apply custom; saved in `.ecsch`.

### 3. Transient RC response

- Open `samples/rc_lowpass.ecsch` → **Simulate** → `Transient` (`dt=1e-5`,
  `tstop=0.004`) → **Run simulation**: input sine and smoothed capacitor sine;
  toggle traces above the plot.
- DC divider: Battery 10 V + equal resistors → DC gives middle node 5 V.

### 4. Digital logic and EWB instrument windows

- Open `labs_for_tests/lr4/kn/lr_4_async_rs_i_ne.ewb`: Word Generator and Logic
  Analyzer open automatically with dark modern windows; the `.ewb` pattern loads
  into the word buffer; **Step/Burst/Run** drive outputs and LA captures.
- Word Generator: Address/Edit/Current/Initial/Final fields; **Cycle** toggles
  periodic runs; **Breakpoint** stops cycle at current address; **Pattern…** opens
  the full 16-bit buffer and presets (Clear, Up count, Down, Shift >>/<<);
  double-click a list row for inline word editing (`10` → `0010`, `ABC` →
  `0ABC`, Enter/blur commits); LEDs/Binary/ASCII edit the word at Edit address;
  Frequency in kHz with spinner adjusts Cycle period and LA time base.
- Logic Analyzer: only actually wired channels are shown (no unconnected flat
  channels); no `T1`/`T2`/`TRG` labels and no full-height blue T2 stripe in the
  plot; draggable T1/T2 cursors; time and channel word fields; Clocks per
  division edits the horizontal scale; Clock Set (period/channel, External,
  Qualifier); Trigger Set (16-channel `0/1/x` pattern, edge, channel, Apply,
  Clear); Run/Reset/Stop; Scrollbar toggles the blue horizontal scroll strip;
  vertical channel scrolling when many channels are wired.
- Drag instrument windows by the title bar; resize from any edge/corner or the
  painted bottom-right grip; contents reflow.
- Close with `X`/`Esc`; double-click the Word Generator or Logic Analyzer symbol
  on the sheet to reopen.
- **Function Generator / MultiMeter / Oscilloscope**: build a loop with
  Function Generator (`+` pin2 → 1 kΩ resistor → `COM` pin1 → ground), attach
  Oscilloscope CH1 (pin0) to the resistor output and CH2 (pin1) to ground, and
  MultiMeter `+` (pin1) / `−` (pin0) across the resistor. Double-click each
  symbol:
  - Function Generator: switch Sine/Square/Triangle, amplitude 2 V, frequency
    1 kHz, DC offset 0.5 V; values persist in the component when saved to
    `.ecsch`.
  - Oscilloscope: Run captures CH1/CH2; set Trigger to CH1, level 0.5 V, rising;
    hover the plot for time/voltage readout; unconnected channels are disabled.
  - MultiMeter: Voltage DC shows the offset (0.5 V), AC RMS shows ~1.41 V for a
    2 V sine; Current mode inserts an ammeter and reports DC current; Resistance
    zeroes independent sources and reports e.g. 500 Ω for two 1 kΩ resistors in
    parallel (2 kΩ divider).

### 4a. Lab 1 checks (variants 7 and 8)

- `labs_for_tests/lr1/varik8_with_otricanie.ewb` (variant 8: `Final=03E7`,
  `V=0..9`, 6 `Nand4` + 4 `Not` + 10 `ProbeR`) and
  `labs_for_tests/lr1/Varik7_NE_inversiya.ewb` (variant 7: `Final=0100`,
  `V=0..6`, 6 `And4` + 4 `Not` + 10 `ProbeR`).
- Variant 8: Word Generator shows `0000..0009`, then `0000`; Step moves Current
  to `0001`; Burst produces 1000 samples (`0000..03E7`) and pulses in LA;
  ProbeR indicators light only on logic 1.
- Variant 7: Burst produces 257 samples (`Final=0100`) and indicator changes.

### 4b. EWB look, settings and GOST style

- `lr3_v26.ewb`: `HA`/`FA` EWB blocks (`A/B/Ci/Co/Σ`) with wires landing exactly
  on pins; after Step/Burst/Run ProbeR indicators follow adder logic.
- `lr2/varik18_6_na_1.ewb`: 6-input Or6 and 3-terminal switch.
- `lr4/kn/lr_4_d_trigger.ewb`: Word Generator trigger pin 16.
- `EWB512/CIRCUITS/7805.ewb`: MacroIcon `7805` drawn as a block with wire
  indices intact.
- Palette Digital has one dynamic item per type (`Not`, `AND`, `NAND`, `OR`,
  `NOR`, `XOR`, `XNOR`, `ProbeR`, `ProbeB`, `Volt`).
- Settings → `EWB / non-GOST` vs `GOST (ГОСТ)` switches immediately; test on
  `STEPDRV.EWB` and `555-1.ewb`. GOST uses unified-size rectangular gates with
  `&`/`1`/`≥1`/`=1`, rectangular resistors, coils, switches and sources.
- `STEPDRV.EWB`: rotated ProbeR circles/leads, clock source (circle with square
  wave and blue `1 kHz/50%`), `+Vcc` Volt, JK3 flip-flops with `J/K/Q/Q'`, AND/OR
  gates in correct orientation, wires entering pins.
- `555-1.ewb`: EWB orientation (Y up in file), oscilloscope (`Instrument 4`)
  with screen and four terminals, long ground glyph, four-plate battery, blue
  labels `3.3 k Ohm`, `0.01 uF`, 555 pin names.
- Clicking a component changes its outline to red without fill; selected
  component shows Reference.
- `amp.ewb`/`1HP-FILT.EWB`: op-amps, potentiometer wiper, capacitors, resistors,
  LED labels, Function Generator (`Instrument 2`) and Bode Plotter
  (`Instrument 5`).

### 4c. Next-wave symbols (21 elements)

- `COMPLEX/adc-dac2.ewb`: `ADC` (70×120, `VIN/VREF±/SOC/OE`, `00..07/EOC`),
  `DAC` pentagon (`0..7`, `+/-`, mark under `DAC`), two adjacent `Seg7D` frames
  with base bars and a 10-unit gap; `adc-dac1.ewb`: `VDA` output at pentagon tip.
- `74151.ewb`: 16 pins, numbers `1..8`/`16..9`, names
  `D3..D0/Y/W/G'/GND` + `VCC/D4..D7/A/B/C`, bubble only on `G'`, `74151` label
  below left.
- `7493.ewb`: 14 pins, `CKB/RO1/RO2/NC/VCC/NC/NC` +
  `CKA/NC/QA/QD/GND/QB/QC`, VCC lead protrudes left, `7493` label.
- `alu'181.ewb` / `COMPLEX/freqcntr.ewb`: `74181` and `count` pin names/numbers
  and active-low bubbles.
- `7805.ewb`, `555VAR.EWB`, `dimmer.ewb`, `sw_modps.ewb`, `amp.ewb`: pot labels
  `[C]/100 Ohm /40%`, `[R]/1 M Ohm /50%` (+ legacy `R0` line), `[P]/40 k Ohm /10%`,
  `V set point` + `[K]/1 k Ohm /75%`, `10 k` + `[D]/1 M Ohm /15%`; wiper arrow
  follows percent value.
- `rectfier.ewb`: `fwb` diamond bridge with four filled diodes, transformers
  labelled `10_to_1`, A/V meters (110×30 double rectangle with `A`/`V`).
  `polysrc.ewb`: `poly` formulas `V1+V3`, `V1V2`, `V1^2`; `am-mod.ewb`/`ampdiv.ewb`:
  `mult` rot0/rot6 with `1 V/V/0 V`; `dig_ana.ewb`: `beeper` `200 Hz`.
- `COMPLEX/faltalrm.ewb`: `Time delay`/`0.1 s`, `TD`, relay `0.01 A`, bulb
  `10 W/25 V` with filament, switch `[Space]`; `dimmer.ewb`: bulb rot3
  `200 W/170 V`; `dig_osc.ewb`: time-delay `0.001 s`; `shuntreg.ewb`: zener `5.1`
  and A/V meters.
- Press a switch hotkey (e.g. `R`/`Space` on `dimmer.ewb`, `5` on
  `varik18_6_na_1.ewb`): status toggles 1↔2, blade changes throws, and Simulate
  connects the corresponding pin.

### 4d. Wires: press-hold-drag and detaching

- **Drag wiring**: in `Wire` (or Select in Combined mode), press and hold on a
  pin, drag to another pin and release — a wire is created. Releasing on empty
  sheet cancels the drag. Click pin → click pin still works.
- **Detach without deleting**: click a wire in Select mode (endpoint circles
  appear), drag an endpoint circle off its pin into empty space — the wire stays,
  the end becomes free and the net opens. Drag the free end onto any pin to
  reattach. `Alt`+drag any wire end works without prior selection. Right-click a
  wire opens “Detach from …”, “Detach both ends”, “Delete wire”.
- **Shift+Delete**: select a component with wires and press `Shift+Delete` (or
  `Shift` + Delete button). Component is removed, wires stay at old pin
  coordinates detached. Normal Delete removes component together with wires.
- Detached wires survive `.ecsch` save/load, do not count in nets/simulation and
  are omitted from `.ewb` export.

### 4e. Wave 3 symbols (21 elements)

- `COMPLEX/faltalrm.ewb`: `ANALOG:scr` with gate pin; `dimmer.ewb`:
  `ANALOG:diac` and `ANALOG:triac` with third gate pin; `voltreg.ewb`/`7805.ewb`:
  `ANALOG:polcap` labelled `200 uF`/`1 uF`; `amdetect.ewb`: circle `+`/`AM` and
  label `2 V/500 kHz/5 kHz`; `bargrph2.ewb`: `bar` 20 pins, 10 segments, `2 V`;
  `bargrph1.ewb`: two `dbar` with 2 bottom pins each, 10 segments, `1 V`/`11 V`.
- `rf_front.ewb`, `fet_curv.ewb`, `ana_dig.ewb`, `bootstra.ewb`, `chop.ewb`,
  `higain.ewb`, `videoamp.ewb`: N-JFET (`2N5457`), N-enhancement MOSFET;
  `fet_curv.ewb` includes `35` CCVS labelled `1 Ohm`; `ideal` models draw no blue
  label. `26/27/30/31` 4-terminal MOSFETs place from Transistors palette.
- `sw_modps.ewb`: `varl` labelled `[C]/400 uH/100%`; `lossxlin.ewb`: `lotra`
  with internal zigzag and label `ltline1`; `translin.ewb`: `trans` without
  zigzag and label `tline1`.
- Rotate `polcap`, `diac/triac/scr`, `varl`, `lotra/trans` and JFETs/MOSFETs/CCVS
  with `R`: pin tables cover all 8 orientation codes.

### 4f. Wave 4 symbols (21 elements)

- Built-in controlled sources/switches in the **Sources** and **Controls**
  palettes: place `32` VCVS, `33` CCCS, `34` VCCS, `36` voltage-controlled
  switch and `37` current-controlled switch. Each has four terminals (control
  pair on the left, output/switch pair on the right), a dashed coupling link
  and `+/-` or current-arrow control markings; rotate with `R` through all
  orientations.
- Built-in library cells from `.ewb` files: `DIGITAL:Vdd` (supply rail) and
  `DIGITAL:Pull` (pull-up/pull-down resistor) each have one bottom pin and draw
  a short labelled glyph. `DIGITAL:Tri` (D/EN/Y triangle), `DIGITAL:Schmitt`
  (hysteresis loop), `DIGITAL:RS` (R/S/Q/Q' block), `DIGITAL:Seg7` (a..g plus
  COM), `DIGITAL:Table` (A..D and Y0..Y3 with a 2x2 grid), and
  `ANALOG:sinewave` / `ANALOG:triwave` (`+`/`-` outputs plus `Vc` control)
  render with deterministic pin tables rotated for all 8 orientation codes.
- Wave 4 group C adds `ANALOG:sqrwave`, `fm`, `fsk`, `pwl` sources,
  `varc` variable capacitor, `cryst` crystal and `analogsw` analog switch with
  the same case-insensitive lookup and 8-code rotation support.
- Select each element and rotate (`R`): pins remain attached to the drawn
  leads; selection bounds follow the terminals. The palette previews and the
  `.ecsch` round-trip should preserve the symbols unchanged. Simulation support
  for these cells remains limited (controlled sources/switches and unsupported
  macro cells emit simulator warnings); this wave is about symbol/pin fidelity.

### 5. Wire colors

- Double-click a wire in Select → 10 basic colors + **Custom color (11th)…**
  (HSV/HEX picker); Apply custom or basic color applies immediately.
- Color persists in `.ecsch`; `.ewb` export keeps only the palette index.

### 6. Importing legacy schematics

- Open `EWB512/CIRCUITS/555-1.ewb` and `EWB512/CIRCUITS/COMPLEX/ua741.ewb`:
  rendered schematics, wires attached, Browser badges `CRC-32 OK`,
  `doc roundtrip exact`.
- `ua741.ewb` is large (121 components), good for zoom/pan checks.

### 7. Settings, language, power, control modes, CLI and MCP

- **Power switch**: top-right `⏻ OFF/ON`. Open `samples/divider.ecsch`: starts
  `OFF`; click → `ON`, DC simulation runs (5 V in Simulate). Click again → `OFF`
  clears result. Pure digital sheet (e.g. `AND` + `ProbeR`) automatically selects
  `Digital` when switched on; `Burst`/`Run` in instrument windows also turn
  power on.
- **Control modes**: Settings → Schematic Control.
  - `Separate` (classic): Select moves/reroutes, Wire (or `W`) connects pins.
  - `Combined`: in Select, drag component bodies and click pin → pin to create
    wires without switching to `Wire`; Esc/right-click cancels an in-progress
    wire; dragging wire segments works too. Mode persists in settings.
- **Settings/language**: open Settings (`Ctrl+,`), switch to Русский — toolbar,
  browser, status/hints, Settings, Help, file/props/simulation dialogs change
  immediately; switch back to English. Restart app: language, symbol style,
  control mode, grid, snap, grid step (5/10/20/25/50), wheel zoom, fit on open,
  auto-open instruments, status bar and delete confirmation restore from the
  platform config path (Linux `$XDG_CONFIG_HOME/electriccraft/settings.json` or
  `~/.config/...`, macOS `~/Library/Application Support/electriccraft/settings.json`,
  Windows `%APPDATA%\electriccraft\settings.json`). Restore defaults resets
  preferences but keeps recent files. Test `EC_LANG=ru EC_GOST=1` without
  touching config. Disable snap to place components off-grid; enable **Confirm
  deletion** and check that Del, Shift+Del and Delete wire ask for confirmation.
  Hold the right mouse button and drag to pan the canvas.
- **Saving**: Save / Save As writes `.ecsch` atomically (with overwrite support on
  Windows); Enter in the filename field confirms; Overwrite appears for an
  existing target; Export `.ewb` writes a copy without changing the active
  `.ecsch` path or its modified state.
- **CLI**: `dist/ec --help`, `info EWB512/CIRCUITS/555-1.ewb`,
  `info samples/divider.ecsch`, `nets EWB512/CIRCUITS/555-1.ewb`,
  `sim samples/divider.ecsch --mode dc` (5 V),
  `convert EWB512/CIRCUITS/555-1.ewb -o /tmp/555.ecsch`,
  `check labs_for_tests/lr4/kn -v`; exit code 0, errors printed `Error: …` without
  panic. Saves/CSV leave no `.tmp-*` files after success.
- **MCP (experimental)**: run `dist/ec mcp` and send JSON-RPC lines
  `initialize`, `notifications/initialized`, `tools/list`, `tools/call`
  (`ec_version`, `ec_sim`, `ec_info` on `.ecsch`). Notifications get no response;
  unknown tool/method returns an error; tool failures use `isError: true`.

### 8. Installation packages and release assets

- From GitHub Release `v<ver>`, verify `SHA256SUMS.txt` checksums for every
  archive/installer.
- **Linux x86_64**: `tar.gz` runs after extracting; `.deb` installs with
  `sudo apt install ./ElectricCraft-<ver>-linux-x86_64.deb` (or `dpkg -i`),
  `.rpm` with `sudo dnf install ./ElectricCraft-<ver>-linux-x86_64.rpm`; check
  `/usr/bin/electriccraft`, `/usr/bin/ec`, desktop entry and icon in the app
  menu; launch app and `ec --version` / `ec sim samples/divider.ecsch --mode dc`.
- **Windows x86_64**: `.zip` is portable; `.msi` installs per-user without UAC
  into `%LOCALAPPDATA%\Programs\ElectricCraft`, creates Start menu and desktop
  shortcuts with the app icon, and uninstalls from Apps & features. `electriccraft.exe`
  and `ec.exe` start without a console window for the GUI; `ec.exe` runs in a
  terminal.
- **macOS universal (open-only)**: `.dmg` contains an ad-hoc signed,
  **not notarized / not Developer ID signed** `ElectricCraft.app` (arm64+x86_64).
  Drag to Applications; on first launch use right-click → Open (or clear
  quarantine) because Gatekeeper warns. `tar.gz` is the portable alternative.
  ArtCraft Launcher treats macOS as open-only (`mac_team = None`) and does not
  auto-install the DMG.
- Check icon proposals in `assets/icons/proposals/preview.png`: four 512×512 PNG
  options; the default packaging icon corresponds to option D (merged square + sine waveform).

## Known limitations (not bugs)

- **Simulator**: `ANALOG:*` macro blocks (555, op-amp macromodels), MOSFET/JFET
  models, controlled sources and sequential digital cells (`DIGITAL:DN`,
  `JK`/`JK3`, counters) are not simulated yet and emit warnings. `Switch` (38)
  uses `status` 1/2 (pin 1/pin 2).
- **Digital inputs/Word Generator**: only wired Word Generator pins are used;
  values come from its pattern/window or Simulate checkboxes when closed.
- **Instruments**: Word Generator, Logic Analyzer, Function Generator,
  MultiMeter and Oscilloscope are interactive; Bode Plotter is still a schematic
  symbol only. Oscilloscope captures transient node voltages (no automatic
  measurements/FFT); MultiMeter supports DC/AC RMS V, DC current and DC
  resistance (no AC sweeps).
- **`.ewb` export**: container/CRC is valid and reopens in ElectricCraft;
  automated verification in original EWB 5.12 is not in CI. Custom wire colors
  (11th) do not transfer arbitrary RGB to `.ewb`. Detached wire ends
  (`free_from`/`free_to`) exist only in `.ecsch`, are ignored by simulation and
  omitted from `.ewb`.
- **Packages**: Windows MSI/zip are unsigned; macOS DMG is open-only/unsigned
  (no Developer ID/notarization); Linux packages are `.deb`/`.rpm`/`tar.gz`.
- **UI details**: file dialogs are a custom dark file manager with places,
  breadcrumbs, sorting, filtering, keyboard navigation, New folder and
  overwrite confirmation; drag & drop onto the window also works.
- **CLI/MCP (preview)**: early agent interfaces; API/tool stability is not
  guaranteed. MCP uses stdio only.

## What to include in feedback

If something is wrong, say what you did, which file/schematic, what you expected
and what you saw (a screenshot helps). Especially useful: inconvenient editor
actions, unclear hints, simulation errors on your lab files, strange rendering of
legacy `.ewb` schematics.
