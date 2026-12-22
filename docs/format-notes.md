# `.ewb` format notes (EWB 5.12)

Summary of the format knowledge used by `ec-ewb`. The format was recovered by
reverse engineering; the implementation in this project is original Rust code.
Russian version: [`format-notes_ru.md`](format-notes_ru.md).

## Container

Header — Latin-1 text with CRLF line endings:

```text
Electronics Workbench Circuit File
Version: 5
Charset: ANSI
Description:
"<description>"
<blank line>
EncryptionType: 2
UsingVectorGraphics: 0
```

For `EncryptionType` 1 and 2 the header is followed immediately by `/` and the
encoded body. For `EncryptionType: 0` the body follows as plain text without `/`.

### EncryptionType 0

The `Project_5_1` / `Project` tree is plain text.

### EncryptionType 1

The body is split into lines; each line holds hex-like character pairs
`((b >> 4) + 'A', (b & 15) + 'A')`. A block of up to 32 bytes (first the tail
remainder of length `len % 32`, then 32-byte blocks) is transformed as follows:

1. Reverse the bytes of the block.
2. XOR each 32-bit little-endian word with `len(file)` and the 4-byte word of
   the rolling key `"In the Big Inning, the Jays hit a homer\0"`; the key offset
   increments by 1 per word and wraps after 36 (0..36).

### EncryptionType 2

1. The document is split into 1024-byte chunks.
2. Each chunk is compressed with PKWARE DCL (`implode`, 2-byte header:
   literal mode 0, dictionary code 4, LSB-first bits; literal is flag 0 + 8
   bits; match is flag 1 + length symbol by table + extra bits + distance
   symbol by table + extra bits; end of block is length 519, bits
   `1 0000000 11111111`).
3. Every compressed byte is encoded as a pair:
   `c1 = (b >> 3) + 0x30`, `c2 = ((b & 7) << 2) + 0x30`.
4. After each chunk: `$`, then `!` and 8 hex digits of the checksum.
5. Lines wrap every 65 characters (including `$`, `!` and hex digits).
6. Checksum = XOR of standard CRC-32 (IEEE) of every decompressed chunk.

## Document

Latin-1 text with CRLF, two-space indentation, a trailing space on field lines
and opening braces, and none on the closing `}`. Root `Project_5_1`:

```text
Project_5_1
  CircuitHeader { ... }
  Circuit
    Preferences { ... }
    Elements
      Comp { PartNum, Position, Value, ModelUnits, Common { RefID }, ModelName, Status, ... }
      Instrument { PartNum, Pos }
      ExtComp { Name "ANALOG:clock", Position, Value, ModelUnits, Common { RefID }, Data, ModelName, Status }
    Wires
      wire { pos i:4 a pa b pb, segs i:2N d1 n1 ..., colour, wire_id, node_p, x_factor, y_factor }
```

- `Position`/`Pos`: `i:3 rot x y`; rotation is a code 0..7.
- `Value`: array of `r`; meaning and units (via `ModelUnits`) depend on the
  part: resistor `[Ω, kΩ, MΩ]`, capacitor `[pF, nF, µF, mF]`, battery
  `[µV, mV, V, kV]`, etc.
- `wire.pos`: element indices `(a, pa, b, pb)` in the order of
  `Comp`/`Instrument`/`ExtComp` blocks.
- `segs`: pairs `(direction code, length)`. Directions: 1=+x, 2=+y, 4=-x, 8=-y;
  diagonals 3, 6, 9, 12. The route starts at pin `a`.
- Absolute pin position: `Position + offset(PartNum, rot, pin)`. Offset tables
  are in `crates/ec-core/src/catalog.rs`. For `ExtComp` and `Instrument`, pin
  coordinates are recovered from wire routes (`Schematic::derive_pins`).
- `NODE` (PartNum 39) — junction point; `CONNECTOR` (PartNum 9) — terminal with
  four pins forming a diamond.

## Useful sources

- `okiner7/ewb-mcp` (MIT) — container modes and codec description.
- `akostt/ewb_mcp` (MIT) — `Project_5_1` tree, PartNum catalog and pin geometry.
- `EWB512/`, `labs_for_tests/` — test corpora.

## Native `.ecsch` format

JSON document:

```json
{
  "format": "electriccraft-schematic",
  "version": 1,
  "description": "...",
  "schematic": {
    "name": "…",
    "components": [ { "id": 0, "kind": {"Builtin": 1}, "ref_id": "R1",
                      "position": {"x": 100, "y": 100}, "rotation": 0,
                      "pins": [[0, -20, -10], [1, 40, -10]],
                      "values": [1.0, 0, 0, 0, 0], "model_units": [1, 0, 0, 0, 0],
                      "model_name": "", "label": null, "status": 0 } ],
    "wires": [ { "from": {"element": 0, "pin": 0}, "to": {"element": 1, "pin": 1},
                 "segments": [[1, 40], [2, 20]], "color": 0,
                 "wire_id": 0, "node": "0", "x_factor": 1.0, "y_factor": 1.0,
                 "custom_color": 15924971 } ]
  }
}
```

- `pins` is present on components created/rotated in the editor and stores
  explicit pin offsets; imported components omit it and use the catalog table
  plus pins recovered from wires.
- `free_from` / `free_to` — optional world coordinates of a detached wire end:
  the wire stays on the sheet and keeps its route, but the open end does not
  connect nets or simulation. Such wires are not exported to `.ewb`.
- `custom_color` — optional RGB (`0xRRGGBB`) custom wire color; overrides
  `color` index (0..9 basic colors, 10 custom slot). `.ewb` cannot represent
  arbitrary color, so export writes only `colour`.
- Virtual instrument components store editable settings in `values` (no format
  version bump): Function Generator `[waveform (0 sine, 1 square, 2 triangle),
  amplitude V, frequency Hz, DC offset V]`; MultiMeter `[mode (0 voltage,
  1 current, 2 resistance)]`. Empty `values` means the defaults (sine, 1 V,
  1 kHz, 0 V offset; voltage mode).
- `.ecsch` files are UTF-8 JSON; a leading UTF-8 BOM is ignored on load and
  saves are atomic (temp file + rename). `derived_pins` is not serialized and is
  recomputed on load. Unknown fields at the schematic level are kept in memory
  and written back verbatim on re-save, so newer schema extensions are not lost.
- `.ewb` export builds a minimal `Project_5_1` (`CircuitHeader`,
  `Circuit/Preferences`, `Elements`, `Wires`) and encodes it as EncryptionType 2.
  Wires with `free_from`/`free_to` are skipped.
