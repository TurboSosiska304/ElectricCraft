//! Wave 4 (c) EWB 5.12 symbol pin geometry.
//!
//! Each group owns its own file so porting work stays isolated. Returned pin
//! offsets use EWB y-up schematic coordinates relative to the component anchor.
//!
//! Owned library cells and base pinouts (before rotation):
//!
//! * `ANALOG:sqrwave` — voltage-controlled square-wave source:
//!   `0` control `-` `(-10, -20)`, `1` control `+` `(-10, 40)`,
//!   `2` output `-` `(30, -20)`, `3` output `+` `(30, 40)`.
//! * `ANALOG:fsk` — voltage-controlled FSK source: same four-terminal layout
//!   as `sqrwave` (control pair on the left, output pair on the right).
//! * `ANALOG:pwl` — voltage-controlled piecewise-linear source: same
//!   four-terminal layout as `sqrwave`.
//! * `ANALOG:fm` — FM source: two-terminal vertical source, `0` output `+`
//!   `(0, 40)`, `1` output `-` `(0, -20)` (same leads as `ANALOG:am`).
//! * `ANALOG:varc` — variable capacitor: two horizontal terminals,
//!   `0` `(-20, 0)`, `1` `(20, 0)` (rot-aware like `polcap`/`varl`).
//! * `ANALOG:cryst` — crystal resonator: two horizontal terminals,
//!   `0` `(-20, 0)`, `1` `(20, 0)` (rot-aware).
//! * `ANALOG:analogsw` — voltage-controlled analog switch:
//!   `0` control `-` `(10, -20)`, `1` control `+` `(10, 40)`,
//!   `2` switch terminal A `(-20, 10)`, `3` switch terminal B `(40, 10)`.
//!
//! Rotation codes `0..=7` follow the EWB library-cell transform used by the
//! other `ANALOG:*` cells (`analog_rotate_offset` in `edit.rs` / `ewb_rot_vec`
//! in the renderer): codes `2` and `6` are the Y/X mirror forms.
//!
//! These names are case-insensitive and are only owned for the `ANALOG`
//! library; unknown cells return `None` so other groups can handle them.

/// Shared geometry of the three controlled sources (sqrwave / fsk / pwl).
const CTRL_SOURCE_PINS: [(u32, i32, i32); 4] = [
    (0, -10, -20), // control -
    (1, -10, 40),  // control +
    (2, 30, -20),  // output -
    (3, 30, 40),   // output +
];

/// FM source (and AM-style vertical source body).
const FM_PINS: [(u32, i32, i32); 2] = [(0, 0, 40), (1, 0, -20)];

/// Variable capacitor and crystal share the horizontal two-terminal layout.
const TWO_TERM_H_PINS: [(u32, i32, i32); 2] = [(0, -20, 0), (1, 20, 0)];

/// Analog switch: control pair vertical through the body, switch contacts
/// horizontal.
const ANALOGSW_PINS: [(u32, i32, i32); 4] = [
    (0, 10, -20), // control -
    (1, 10, 40),  // control +
    (2, -20, 10), // switch A
    (3, 40, 10),  // switch B
];

/// EWB library-cell rotation table (also mirrored in `ec-app` drawing).
fn rotate_offset(rotation: u8, dx: i32, dy: i32) -> (i32, i32) {
    match rotation & 7 {
        0 => (dx, dy),
        1 => (-dy, dx),
        2 => (-dx, dy),
        3 => (dy, dx),
        4 => (dx, -dy),
        5 => (-dy, -dx),
        6 => (-dx, -dy),
        _ => (dy, -dx),
    }
}

fn base_pins(name: &str) -> Option<&'static [(u32, i32, i32)]> {
    match name.to_ascii_lowercase().as_str() {
        "sqrwave" | "fsk" | "pwl" => Some(&CTRL_SOURCE_PINS),
        "fm" => Some(&FM_PINS),
        "varc" | "cryst" => Some(&TWO_TERM_H_PINS),
        "analogsw" => Some(&ANALOGSW_PINS),
        _ => None,
    }
}

/// Static pin table for a built-in part (`PartNum` 32..37) and rotation code.
pub fn builtin_pin_offsets(
    _partnum: u32,
    _rotation: u8,
) -> Option<&'static [(u32, i32, i32)]> {
    None
}

/// Editor base pins for a newly placed built-in part (before quarter-turn rotation).
pub fn builtin_base_pins(_partnum: u32) -> Option<Vec<(u32, i32, i32)>> {
    None
}

/// Pin offsets for a library component (`ANALOG:*`, `DIGITAL:*`, `CHIP:*`).
pub fn external_pin_offsets(
    library: &str,
    name: &str,
    rotation: u8,
) -> Option<Vec<(u32, i32, i32)>> {
    if !library.eq_ignore_ascii_case("ANALOG") {
        return None;
    }
    let base = base_pins(name)?;
    let rot = rotation & 7;
    Some(
        base.iter()
            .map(|&(pin, dx, dy)| {
                let (x, y) = rotate_offset(rot, dx, dy);
                (pin, x, y)
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pins(name: &str, rot: u8) -> Vec<(u32, i32, i32)> {
        external_pin_offsets("ANALOG", name, rot).expect("owned ANALOG cell")
    }

    #[test]
    fn base_pin_tables() {
        let ctrl = vec![(0, -10, -20), (1, -10, 40), (2, 30, -20), (3, 30, 40)];
        assert_eq!(pins("sqrwave", 0), ctrl);
        assert_eq!(pins("fsk", 0), ctrl);
        assert_eq!(pins("pwl", 0), ctrl);
        assert_eq!(pins("fm", 0), vec![(0, 0, 40), (1, 0, -20)]);
        assert_eq!(pins("varc", 0), vec![(0, -20, 0), (1, 20, 0)]);
        assert_eq!(pins("cryst", 0), vec![(0, -20, 0), (1, 20, 0)]);
        assert_eq!(
            pins("analogsw", 0),
            vec![(0, 10, -20), (1, 10, 40), (2, -20, 10), (3, 40, 10)]
        );
    }

    #[test]
    fn all_eight_rotation_codes_transform_pins() {
        let names = ["sqrwave", "fsk", "pwl", "fm", "varc", "cryst", "analogsw"];
        let expected = |rot: u8, dx: i32, dy: i32| match rot & 7 {
            0 => (dx, dy),
            1 => (-dy, dx),
            2 => (-dx, dy),
            3 => (dy, dx),
            4 => (dx, -dy),
            5 => (-dy, -dx),
            6 => (-dx, -dy),
            _ => (dy, -dx),
        };
        for name in names {
            let base = pins(name, 0);
            for rot in 0..8u8 {
                let got = pins(name, rot);
                assert_eq!(got.len(), base.len(), "{name} rot {rot} pin count");
                for (i, &(pin, dx, dy)) in base.iter().enumerate() {
                    let (ex, ey) = expected(rot, dx, dy);
                    assert_eq!(got[i], (pin, ex, ey), "{name} rot {rot} pin {pin}");
                }
            }
        }
    }

    #[test]
    fn rotation_two_and_six_use_library_mirror_table() {
        // varc horizontal pins fold left/right under the library mirror codes.
        assert_eq!(pins("varc", 2), vec![(0, 20, 0), (1, -20, 0)]);
        assert_eq!(pins("varc", 6), vec![(0, 20, 0), (1, -20, 0)]);
        // FM vertical pins keep their vertical offsets under mirror-Y (code 2)
        // and swap top/bottom under mirror-X (code 6) with x unchanged.
        assert_eq!(pins("fm", 2), vec![(0, 0, 40), (1, 0, -20)]);
        assert_eq!(pins("fm", 6), vec![(0, 0, -40), (1, 0, 20)]);
        // 90-degree turns of the horizontal two-terminal parts become vertical.
        assert_eq!(pins("cryst", 1), vec![(0, 0, -20), (1, 0, 20)]);
        assert_eq!(pins("cryst", 5), vec![(0, 0, 20), (1, 0, -20)]);
    }

    #[test]
    fn lookup_is_case_insensitive() {
        for lib in ["ANALOG", "analog", "Analog", "aNaLoG"] {
            for (name, alt) in [
                ("sqrwave", "SqrWave"),
                ("fm", "FM"),
                ("fsk", "fSk"),
                ("pwl", "PWL"),
                ("varc", "VaRc"),
                ("cryst", "CRYST"),
                ("analogsw", "AnalogSW"),
            ] {
                assert_eq!(
                    external_pin_offsets(lib, name, 3),
                    external_pin_offsets("ANALOG", alt, 3),
                    "{lib}:{name}"
                );
            }
        }
    }

    #[test]
    fn unowned_names_and_libraries_return_none() {
        for lib in ["DIGITAL", "CHIP", "ANALOGX", ""] {
            assert!(external_pin_offsets(lib, "sqrwave", 0).is_none());
            assert!(external_pin_offsets(lib, "varc", 0).is_none());
        }
        for name in [
            "sinewave", "triwave", "am", "555", "clock", "unknown", "",
        ] {
            assert!(
                external_pin_offsets("ANALOG", name, 0).is_none(),
                "ANALOG:{name} should not be owned by wave4_c"
            );
        }
        assert!(builtin_pin_offsets(33, 0).is_none());
        assert!(builtin_base_pins(33).is_none());
    }
}
