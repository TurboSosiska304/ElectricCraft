# ElectricCraft icon proposals

Four 512×512 app-icon concepts, all authored for ElectricCraft in the same
rounded-square family so they work in the Linux app menu, Windows Start menu /
MSI and macOS Dock/Finder. Russian version: [`README_ru.md`](README_ru.md).

![Icon proposals contact sheet](preview.png)

| Option | File | Concept |
|---|---|---|
| A — Circuit Bolt | [`icon-a-circuit-bolt.svg`](icon-a-circuit-bolt.svg) / `.png` | Deep-blue → cyan gradient tile, white lightning bolt, glowing circuit traces with terminal pads. Reads clearly at 16–32 px and matches the app's blue label/blue accent language. |
| B — Chip & Bolt | [`icon-b-chip-bolt.svg`](icon-b-chip-bolt.svg) / `.png` | Indigo tile, cyan-outlined IC package with pins, yellow bolt. Strong "electronics" signal; busier at small sizes. |
| C — Terminal E | [`icon-c-terminal-e.svg`](icon-c-terminal-e.svg) / `.png` | Letter **E** drawn as PCB traces ending in pads, amber spark. Most literal "ElectricCraft" monogram; spark breaks the silhouette at small sizes. |
| **D — Signal Probe** (selected default) | [`icon-d-signal-probe.svg`](icon-d-signal-probe.svg) / `.png` | Oscilloscope grid with the square pulse flowing directly into the sine half-wave (no baseline gap between the П-shaped pulse and the sine; together they form a stylized E) and red/blue probe dots. |

## Selected default and generated package assets

Option **D** is used as the packaging default, with the square pulse and sine
joined into one continuous waveform without a gap. The SVG sources remain the
editable originals; swapping icons only requires re-running the packaging
scripts after replacing `assets/icons/electriccraft*`:

- `assets/icons/electriccraft.png` — 512×512 PNG used by the Linux `.desktop`
  entry, Crafting Hub / Launcher listing metadata (≤256 KiB requirement).
- `assets/icons/electriccraft-1024.png` — 1024×1024 source used by the macOS
  packaging script to build the `.icns` via `sips` + `iconutil`.
- `assets/icons/electriccraft.ico` — multi-resolution 256/128/64/48/32/16 ICO
  used by the Windows MSI and Start-menu/desktop shortcuts.

## Regenerating

```bash
for name in icon-a-circuit-bolt icon-b-chip-bolt icon-c-terminal-e icon-d-signal-probe; do
  rsvg-convert -w 512 -h 512 "assets/icons/proposals/$name.svg" \
    -o "assets/icons/proposals/$name.png"
done
magick montage assets/icons/proposals/icon-*.png -tile 2x2 -geometry 256x256+24+24 \
  -background '#0f172a' assets/icons/proposals/preview.png
# selected default:
rsvg-convert -w 512 -h 512 assets/icons/proposals/icon-d-signal-probe.svg \
  -o assets/icons/electriccraft.png
rsvg-convert -w 1024 -h 1024 assets/icons/proposals/icon-d-signal-probe.svg \
  -o assets/icons/electriccraft-1024.png
magick assets/icons/electriccraft.png -define icon:auto-resize=256,128,64,48,32,16 \
  assets/icons/electriccraft.ico
```

`preview.png` is for review only and is not shipped inside installers.
