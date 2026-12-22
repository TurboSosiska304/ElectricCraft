# ElectricCraft 0.1.0 roadmap

Russian version: [`ROADMAP_ru.md`](ROADMAP_ru.md).

Current line: `0.0.x` (latest `0.0.7`).  
Target: **`0.1.0` — first broadly usable public preview**, not a 1.0 stability
promise. The goal is that a student, engineer or lab user can install
ElectricCraft with a package manager, open common EWB 5.12 lab schematics, edit
and simulate them, use the main virtual instruments, and get honest known
limitations.

Priority legend: **P0** — release blocker for `0.1.0`; **P1** — desirable if
time permits, otherwise documented and moved after `0.1.0`.

## 1. Simulator coverage and robustness (P0)

- [ ] MOSFET and JFET models for built-ins `22..=31`, matching `.ewb` value
  conventions (`ModelUnits`, model names) and tested on `fet_curv.ewb`,
  `rf_front.ewb`, `higain.ewb`, `videoamp.ewb`.
- [ ] Controlled sources `32..=34`, CCVS `35` regression checks, and controlled
  switches `36/37`.
- [ ] `ANALOG:*` macro blocks needed by common lab circuits: at least 555 timer,
  op-amp macromodel blocks and `fwb`/`poly`/`mult` behaviour where practical.
  Unsupported cells must emit a clear warning instead of silently doing nothing.
- [ ] Sequential digital cells: `DIGITAL:DN`, `JK`/`JK3`, counters (`7493`,
  `count`) and ALU/library cells (`74181`, `74151`) required by the lab corpus.
- [ ] Mixed analogue/digital simulation: logic-driven switches, analogue
  thresholds for probes/Logic Analyzer, Word Generator driving analogue/digital
  interfaces consistently.
- [ ] Solver robustness: convergence fallbacks (gmin stepping / source stepping
  or equivalent), transient step rejection, clear diagnostics for singular
  matrices and floating nodes.
- [ ] Simulation regressions: DC operating point, RC/RL transient, diode/BJT,
  digital gates/adders/flip-flops/counters and mixed circuits with reference
  values in `crates/ec-sim/tests/`.

## 2. Virtual instruments (P0/P1)

P0 for `0.1.0`:

- [x] Interactive **Oscilloscope**: four probe channels, dt/tstop capture,
  channel selection, rising/falling trigger and hover cursor readout of time and
  channel voltages.
- [x] Interactive **Function Generator**: sine/square/triangle, frequency,
  amplitude and DC offset in the window, stored in the component and applied
  to the live circuit.
- [x] Interactive **Multimeter**: DC/AC RMS voltage, DC current (ideal ammeter
  branch) and DC resistance (sources deactivated, 1 A test current).
- [ ] Polish Word Generator and Logic Analyzer edge cases (persistence of
  settings, hotkeys, localization) and cover them with tests.

P1 (can slip to post-`0.1.0`):

- [ ] **Bode Plotter** with AC sweep analysis.
- [ ] Instrument layout presets / remembering window positions between runs.

## 3. Editor and project workflow (P0)

- [x] Copy / paste / duplicate for components and attached wires (`Ctrl+C` /
  `Ctrl+V` / `Ctrl+D`) with fresh designators, offsets and undo/redo; copying a
  wire duplicates both endpoint components and remaps the wire.
- [x] Unsaved-changes prompt (Save / Discard / Cancel) on New, Open, drop and
  window close; recent files list on the start screen persisted in settings.
- [x] Multi-select (Shift+click, `Ctrl+A`) and rubber-band marquee selection;
  group drag, copy, paste, duplicate, rotate, nudge and delete.
- [x] Overwrite confirmation in the Save/Export dialog; undo/redo coverage audit
  for every mutation remains to be checked.
- [x] File manager dialogs: Places sidebar, back/forward/up history,
  breadcrumbs, path entry, sortable columns, filter, All files/Hidden toggles,
  keyboard arrows/Enter, double-click, New folder, overwrite confirmation and
  target path preview; clear errors for missing paths/unsupported files.
- [ ] Keyboard shortcuts reference in Help; complete EN/RU localization audit for
  new UI strings.
- [x] Grid/high-DPI/zoom polish: DPI-aware floating window sizes/positions and
  resize handles (outer visible border), tested for scaled logical screens.
- [x] Keep `.ecsch` backward compatible; tolerate UTF-8 BOM, preserve unknown
  schematic-level JSON fields and document schema/versioning rules.

## 4. EWB 5.12 compatibility and format hardening (P0)

- [ ] Port remaining pin-verified `CHIP:*`, `ANALOG:*` and uncommon built-ins
  (`MacroIcon`, connectors, miscellaneous parts) against original EWB 5.12.
- [ ] Keep the corpus round-trip byte-exact (37 lab + 99 EWB512 files) and add
  malformed/truncated/complex-file tests so bad input produces `Error: …`
  without panics.
- [ ] Verify exported `.ewb` files in original EWB 5.12 (manual checklist in
  `TESTING.md`, optionally Wine automation); document intentional deviations
  (detached wire ends exist only in `.ecsch`, custom RGB wire colours fall back
  to the palette index).
- [ ] Performance pass on large schematics (`ua741.ewb`, 121 components): load,
  pan/zoom, edit and simulation stay responsive; no unbounded memory growth.

## 5. Distribution and packaging (P0 for AUR/Homebrew/winget, P1 for the rest)

- [ ] **AUR:** publish `electriccraft-bin` with `PKGBUILD` + `.SRCINFO` built
  from the tagged Linux `.tar.gz`; verify with `namcap` and clean `makepkg`;
  users install with `yay -S electriccraft-bin` / `paru -S electriccraft-bin`.
- [ ] **Homebrew:** create `TurboSosiska304/homebrew-tap` with
  `Casks/electriccraft.rb` pointing to the macOS DMG with `SHA256SUMS.txt`
  checksum and explicit open-only caveats (`brew audit`, test install); optional
  CLI formula later.
- [ ] **winget:** submit manifest for the per-user `.msi`
  (`TurboSosiska304.ElectricCraft`) to `microsoft/winget-pkgs`.
- [ ] **Scoop:** maintain `scoop-bucket` manifest for the Windows `.zip`.
- [x] Automate package-manager metadata generation in `release.yml`:
  `scripts/gen-package-manifests.py` renders `PKGBUILD`/`.SRCINFO`, Cask,
  winget and Scoop manifests from the release version and checksums and uploads
  them as the `ElectricCraft-manifests-v<ver>` artifact.
- [ ] Push the generated manifests to AUR, the Homebrew tap, winget-pkgs and a
  Scoop bucket once maintainer accounts/credentials are configured.
- [ ] Add install/uninstall smoke checks on clean Linux, Windows and macOS
  runners (package contents, shortcuts/desktop entry, `ec --version`).
- [ ] Keep `.deb`/`.rpm`/`.tar.gz` and `.msi`/`.zip` and `.dmg`/`.tar.gz` plus
  `SHA256SUMS.txt` in every release.
- [ ] Document signing status in every package: Windows MSI unsigned; macOS
  ad-hoc signed, **open-only** (`mac_team = None`). If Developer ID /
  Authenticode certificates become available, sign/notarize and enable macOS
  Launcher installation.

P1:

- [ ] AppImage and Flatpak manifests (Flathub submission), optionally Snap and
  Fedora COPR.
- [ ] Linux arm64 builds.

## 6. CLI and experimental MCP (P0)

- [ ] Freeze and document the `0.1.0` CLI surface (`info`, `dump`, `decode`,
  `encode`, `nets`, `json`, `pins`, `check`, `convert`, `sim`, `parts`, `mcp`),
  exit codes and `ec sim --csv` column schema.
- [x] Add CLI integration tests runnable on all three platforms; keep
  `ec --version` consistent with workspace version (CI smoke-tests binaries).
- [x] Keep `ec mcp` explicitly labeled **experimental preview**; add stdio
  protocol tests, document all tools, validate JSON-RPC/arguments and make no
  network access.

## 7. ArtCraft and community listing (P0)

- [ ] Submit ElectricCraft to Crafting Hub (`https://craft.ing/submit`) using
  `artcraft/listing.json`; update screenshots to show the selected option D icon.
- [ ] Open the community-app proposal/PR for `storytold/craft-launcher`
  (`kind = community`, `mac_team = None`, open-only on macOS) and answer review
  feedback.
- [x] For `0.0.7`: sync `artcraft/listing.json` / `launcher-entry.toml` /
  submission notes with the released assets, use Launcher-compatible Windows
  names (`windows-x64.msi`, `windows-x64-portable.zip`) and validate metadata in
  CI via `scripts/check-artcraft.py`.
- [ ] Sync `artcraft/listing.json` / `launcher-entry.toml` with the `0.1.0`
  asset names and final icon; keep Russian submission notes in sync.

## 8. Quality, documentation and release engineering (P0)

- [ ] Green `cargo test --locked --workspace` and `cargo check --all-targets`
  on Linux, Windows and macOS; cross-target checks stay green.
- [ ] Add regression/UI scenario tests for the features added in this roadmap.
- [x] Add `CHANGELOG.md` (and `CHANGELOG_ru.md`); installation instructions per
  platform live in README/BUILDING (open-only macOS first-launch included);
  detailed troubleshooting guide remains a nice-to-have.
- [ ] Keep English primary docs and `*_ru.md` counterparts synchronized:
  README, TESTING, AGENTS, BUILDING, ARTCRAFT, ROADMAP, format notes.
- [ ] Release-candidate pass: tag `v0.1.0-rc.1`, verify all artifacts and
  checksums, run the full manual checklist, fix blockers, then publish
  `v0.1.0` with final `SHA256SUMS.txt`.

## Post-0.1.0 backlog (P1+)

- [ ] AC analysis and Bode Plotter.
- [ ] SPICE netlist / CSV import-export, optional PCB netlist export.
- [ ] Custom symbols, hierarchical sheets, multi-window editing.
- [ ] Additional themes/accessibility and optional software-rendering fallback.
- [ ] Optional WASM build / browser preview of schematics.
- [ ] Linux arm64 packages and additional package managers.

## Definition of done for 0.1.0

- [ ] All P0 items above are checked or explicitly deferred with a documented
  reason and listed in README limitations.
- [ ] Workspace tests pass on Linux, Windows and macOS; release workflow
  produces all seven assets plus `SHA256SUMS.txt` and verifies checksums.
- [ ] A clean install works from Linux `.deb`/`.rpm`/`.tar.gz` and AUR,
  Windows `.msi`/`.zip` and winget/Scoop, macOS `.dmg`/`.tar.gz` with manual
  open-only instructions (or Homebrew Cask caveats).
- [ ] Common lab EWB files open, edit, simulate and run the main instruments;
  EWB corpus stays byte-exact on round-trip and exported `.ewb` is verified.
- [ ] Crafting Hub listing is submitted and the Launcher community proposal is
  opened; metadata matches the `0.1.0` release and selected icon D.
- [ ] README/TESTING/AGENTS/BUILDING/ARTCRAFT/ROADMAP and the Russian versions
  describe the actual behavior, packages and known limitations honestly.
