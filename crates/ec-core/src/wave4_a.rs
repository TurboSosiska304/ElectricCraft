//! Wave 4 (a) EWB 5.12 symbol pin geometry.
//!
//! Owns built-in controlled sources (`PartNum` 32..=34), controlled switches
//! (`36`, `37`) and the `DIGITAL:Vdd` / `DIGITAL:Pull` single-pin cells.
//! Returned pin offsets use EWB y-up schematic coordinates relative to the
//! component anchor.

use crate::model::orientation_transform;

/// Base (rotation 0) four-terminal footprint shared by the controlled sources
/// and controlled switches:
/// - pin 0: upper-left control terminal (`+` for voltage control),
/// - pin 1: lower-left control terminal (`-` for voltage control),
/// - pin 2: lower-right output/switch terminal,
/// - pin 3: upper-right output/switch terminal.
const FOUR_PIN_BASE: [(u32, i32, i32); 4] = [
    (0, -10, 40),
    (1, -10, -20),
    (2, 30, -20),
    (3, 30, 40),
];

/// Const equivalent of `orientation_transform` for building static tables.
const fn rotate_point(rotation: u8, dx: i32, dy: i32) -> (i32, i32) {
    match rotation & 7 {
        0 => (dx, dy),
        1 => (-dy, dx),
        2 => (-dx, -dy),
        3 => (dy, dx),
        4 => (dx, -dy),
        5 => (-dy, -dx),
        6 => (-dx, dy),
        _ => (dy, -dx),
    }
}

const fn rotated_table(base: [(u32, i32, i32); 4], rotation: u8) -> [(u32, i32, i32); 4] {
    let mut out = [(0, 0, 0); 4];
    let mut i = 0;
    while i < 4 {
        let (pin, dx, dy) = base[i];
        let (x, y) = rotate_point(rotation, dx, dy);
        out[i] = (pin, x, y);
        i += 1;
    }
    out
}

const FOUR_PIN_TABLE: [[(u32, i32, i32); 4]; 8] = [
    rotated_table(FOUR_PIN_BASE, 0),
    rotated_table(FOUR_PIN_BASE, 1),
    rotated_table(FOUR_PIN_BASE, 2),
    rotated_table(FOUR_PIN_BASE, 3),
    rotated_table(FOUR_PIN_BASE, 4),
    rotated_table(FOUR_PIN_BASE, 5),
    rotated_table(FOUR_PIN_BASE, 6),
    rotated_table(FOUR_PIN_BASE, 7),
];

/// Static pin table for a built-in part (`PartNum` 32..37) and rotation code.
pub fn builtin_pin_offsets(
    partnum: u32,
    rotation: u8,
) -> Option<&'static [(u32, i32, i32)]> {
    match partnum {
        32..=34 | 36 | 37 => Some(&FOUR_PIN_TABLE[(rotation & 7) as usize][..]),
        _ => None,
    }
}

/// Editor base pins for a newly placed built-in part (before quarter-turn rotation).
pub fn builtin_base_pins(partnum: u32) -> Option<Vec<(u32, i32, i32)>> {
    match partnum {
        32..=34 | 36 | 37 => Some(FOUR_PIN_BASE.to_vec()),
        _ => None,
    }
}

/// Base pin offset for the single-pin `DIGITAL:Vdd` / `DIGITAL:Pull` cells:
/// the terminal is at the bottom of the glyph in rotation 0.
fn external_base_pin(library: &str, name: &str) -> Option<(i32, i32)> {
    if !library.eq_ignore_ascii_case("DIGITAL") {
        return None;
    }
    if name.eq_ignore_ascii_case("Vdd") || name.eq_ignore_ascii_case("Pull") {
        Some((0, -20))
    } else {
        None
    }
}

/// Pin offsets for a library component (`ANALOG:*`, `DIGITAL:*`, `CHIP:*`).
pub fn external_pin_offsets(
    library: &str,
    name: &str,
    rotation: u8,
) -> Option<Vec<(u32, i32, i32)>> {
    let (dx, dy) = external_base_pin(library, name)?;
    let (x, y) = orientation_transform(rotation, dx, dy);
    Some(vec![(0, x, y)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_geometry_covers_all_rotations() {
        for partnum in [32_u32, 33, 34, 36, 37] {
            let base = builtin_base_pins(partnum).expect("owned builtin base pins");
            assert_eq!(base.len(), 4, "part {partnum} must have four terminals");
            assert_eq!(
                builtin_pin_offsets(partnum, 0).unwrap(),
                base.as_slice(),
                "base pins must match rotation 0"
            );

            for rotation in 0..=7u8 {
                let pins = builtin_pin_offsets(partnum, rotation)
                    .unwrap_or_else(|| panic!("part {partnum} rot {rotation} missing"));
                assert_eq!(pins.len(), 4);
                let mut ids: Vec<u32> = pins.iter().map(|&(p, _, _)| p).collect();
                ids.sort_unstable();
                assert_eq!(ids, vec![0, 1, 2, 3]);
                for &(p, dx, dy) in pins {
                    let (bd_dx, bd_dy) = base.iter().find(|&&(bp, _, _)| bp == p).map(|&(_, x, y)| (x, y)).unwrap();
                    assert_eq!(
                        (dx, dy),
                        orientation_transform(rotation, bd_dx, bd_dy),
                        "part {partnum} rot {rotation} pin {p}"
                    );
                }
            }
        }
    }

    #[test]
    fn unowned_builtins_return_none() {
        for partnum in [0_u32, 1, 15, 31, 35, 38, 39, 40, 99] {
            assert!(builtin_pin_offsets(partnum, 0).is_none(), "part {partnum}");
            assert!(builtin_base_pins(partnum).is_none(), "part {partnum}");
        }
    }

    #[test]
    fn digital_vdd_and_pull_single_pin_and_case_insensitive() {
        for library in ["DIGITAL", "digital", "Digital"] {
            for name in ["Vdd", "VDD", "vdd", "Pull", "PULL", "pull"] {
                assert_eq!(
                    external_pin_offsets(library, name, 0),
                    Some(vec![(0, 0, -20)]),
                    "{library}:{name}"
                );
                for rotation in 0..=7u8 {
                    let pins = external_pin_offsets(library, name, rotation).unwrap();
                    assert_eq!(pins.len(), 1);
                    assert_eq!(pins[0].0, 0);
                    assert_eq!(
                        (pins[0].1, pins[0].2),
                        orientation_transform(rotation, 0, -20)
                    );
                }
            }
        }
    }

    #[test]
    fn unowned_external_cells_return_none() {
        assert!(external_pin_offsets("DIGITAL", "And2", 0).is_none());
        assert!(external_pin_offsets("DIGITAL", "Vss", 0).is_none());
        assert!(external_pin_offsets("DIGITAL", "Probe", 0).is_none());
        assert!(external_pin_offsets("ANALOG", "Vdd", 0).is_none());
        assert!(external_pin_offsets("ANALOG", "Pull", 0).is_none());
        assert!(external_pin_offsets("CHIP", "Vdd", 0).is_none());
    }
}
