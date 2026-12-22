//! Wave 4 (b) EWB 5.12 symbol pin geometry.
//!
//! Each group owns its own file so porting work stays isolated. Returned pin
//! offsets use EWB y-up schematic coordinates relative to the component anchor.
//!
//! Owned library cells and pinouts (base orientation, before rotation):
//!
//! * `DIGITAL:Tri` — tri-state buffer:
//!   `0` data input `(-20, 0)`, `1` enable input `(10, -20)`,
//!   `2` output `(40, 0)`.
//! * `DIGITAL:Schmitt` — Schmitt trigger:
//!   `0` input `(-20, 0)`, `1` output `(40, 0)`.
//! * `DIGITAL:RS` — RS flip-flop:
//!   `0` R `(-20, 10)`, `1` S `(-20, -10)`,
//!   `2` Q `(40, 10)`, `3` Q' `(40, -10)`.
//! * `DIGITAL:Seg7` — raw 7-segment display (no decoder):
//!   `0..=6` segments `a..=g`, left side at `(-20, 30 - 10*i)`;
//!   `7` common `COM` on the right at `(40, 0)`.
//! * `DIGITAL:Table` — 4-input / 4-output lookup table / truth table block:
//!   `0..=3` inputs `A..=D` left side at `(-20, 15 - 10*i)`;
//!   `4..=7` outputs `Y0..=Y3` right side at `(40, 15 - 10*i)`.
//! * `ANALOG:sinewave` — voltage-controlled sine wave source:
//!   `0` output `+` `(0, 40)`, `1` output `-` `(0, -20)`,
//!   `2` control voltage `Vc` `(40, 10)`.
//! * `ANALOG:triwave` — voltage-controlled triangle wave source:
//!   same pinout as `ANALOG:sinewave`.
//!
//! Rotation codes `0..=7` use `ec_core::orientation_transform`, matching the
//! dihedral transforms used by the rest of the schematic model.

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

/// Rotate an `(dx, dy)` pin offset with the EWB orientation code.
fn rotate_pins(base: &[(u32, i32, i32)], rotation: u8) -> Vec<(u32, i32, i32)> {
    base.iter()
        .map(|&(pin, dx, dy)| {
            let (x, y) = crate::orientation_transform(rotation, dx, dy);
            (pin, x, y)
        })
        .collect()
}

/// Pin offsets for a library component (`ANALOG:*`, `DIGITAL:*`, `CHIP:*`).
///
/// Lookup is case-insensitive for both library and cell name. Returns `None`
/// for cells not owned by this group.
pub fn external_pin_offsets(
    library: &str,
    name: &str,
    rotation: u8,
) -> Option<Vec<(u32, i32, i32)>> {
    let rot = rotation & 7;
    if library.eq_ignore_ascii_case("DIGITAL") {
        if name.eq_ignore_ascii_case("Tri") {
            return Some(rotate_pins(&[(0, -20, 0), (1, 10, -20), (2, 40, 0)], rot));
        }
        if name.eq_ignore_ascii_case("Schmitt") {
            return Some(rotate_pins(&[(0, -20, 0), (1, 40, 0)], rot));
        }
        if name.eq_ignore_ascii_case("RS") {
            return Some(rotate_pins(
                &[
                    (0, -20, 10),
                    (1, -20, -10),
                    (2, 40, 10),
                    (3, 40, -10),
                ],
                rot,
            ));
        }
        if name.eq_ignore_ascii_case("Seg7") {
            return Some(rotate_pins(
                &[
                    (0, -20, 30),
                    (1, -20, 20),
                    (2, -20, 10),
                    (3, -20, 0),
                    (4, -20, -10),
                    (5, -20, -20),
                    (6, -20, -30),
                    (7, 40, 0),
                ],
                rot,
            ));
        }
        if name.eq_ignore_ascii_case("Table") {
            return Some(rotate_pins(
                &[
                    (0, -20, 15),
                    (1, -20, 5),
                    (2, -20, -5),
                    (3, -20, -15),
                    (4, 40, 15),
                    (5, 40, 5),
                    (6, 40, -5),
                    (7, 40, -15),
                ],
                rot,
            ));
        }
        return None;
    }
    if library.eq_ignore_ascii_case("ANALOG") {
        if name.eq_ignore_ascii_case("sinewave") || name.eq_ignore_ascii_case("triwave") {
            return Some(rotate_pins(&[(0, 0, 40), (1, 0, -20), (2, 40, 10)], rot));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orientation_transform;

    const OWNED: &[(&str, &str, usize)] = &[
        ("DIGITAL", "Tri", 3),
        ("DIGITAL", "Schmitt", 2),
        ("DIGITAL", "RS", 4),
        ("DIGITAL", "Seg7", 8),
        ("DIGITAL", "Table", 8),
        ("ANALOG", "sinewave", 3),
        ("ANALOG", "triwave", 3),
    ];

    #[test]
    fn pin_tables_for_all_rotations() {
        for &(lib, name, count) in OWNED {
            let base = external_pin_offsets(lib, name, 0).expect("owned cell");
            assert_eq!(base.len(), count, "{lib}:{name} pin count");
            for rot in 0u8..8 {
                let rotated = external_pin_offsets(lib, name, rot).expect("owned cell");
                assert_eq!(rotated.len(), count, "{lib}:{name} rot {rot}");
                for (i, &(pin, dx, dy)) in base.iter().enumerate() {
                    let (ex, ey) = orientation_transform(rot, dx, dy);
                    assert_eq!(
                        rotated[i],
                        (pin, ex, ey),
                        "{lib}:{name} rot {rot} pin {pin}"
                    );
                }
            }
            assert_eq!(external_pin_offsets(lib, name, 8).unwrap(), base);
        }
    }

    #[test]
    fn exact_base_pin_offsets() {
        assert_eq!(
            external_pin_offsets("DIGITAL", "Tri", 0).unwrap(),
            vec![(0, -20, 0), (1, 10, -20), (2, 40, 0)]
        );
        assert_eq!(
            external_pin_offsets("DIGITAL", "Schmitt", 0).unwrap(),
            vec![(0, -20, 0), (1, 40, 0)]
        );
        assert_eq!(
            external_pin_offsets("DIGITAL", "RS", 0).unwrap(),
            vec![
                (0, -20, 10),
                (1, -20, -10),
                (2, 40, 10),
                (3, 40, -10)
            ]
        );
        assert_eq!(
            external_pin_offsets("DIGITAL", "Seg7", 0).unwrap(),
            (0..7u32)
                .map(|i| (i, -20, 30 - i as i32 * 10))
                .chain(std::iter::once((7, 40, 0)))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            external_pin_offsets("DIGITAL", "Table", 0).unwrap(),
            vec![
                (0, -20, 15),
                (1, -20, 5),
                (2, -20, -5),
                (3, -20, -15),
                (4, 40, 15),
                (5, 40, 5),
                (6, 40, -5),
                (7, 40, -15)
            ]
        );
        let analog = vec![(0, 0, 40), (1, 0, -20), (2, 40, 10)];
        assert_eq!(
            external_pin_offsets("ANALOG", "sinewave", 0).unwrap(),
            analog
        );
        assert_eq!(
            external_pin_offsets("ANALOG", "triwave", 0).unwrap(),
            analog
        );
    }

    #[test]
    fn lookup_is_case_insensitive() {
        let cases = [
            ("digital", "tri", "DIGITAL", "Tri"),
            ("DiGiTaL", "SCHMITT", "DIGITAL", "Schmitt"),
            ("digital", "rs", "DIGITAL", "RS"),
            ("DIGITAL", "seg7", "DIGITAL", "Seg7"),
            ("digital", "TABLE", "DIGITAL", "Table"),
            ("analog", "SINEWAVE", "ANALOG", "sinewave"),
            ("AnAlOg", "TriWave", "ANALOG", "triwave"),
        ];
        for (lib, name, canon_lib, canon_name) in cases {
            for rot in 0u8..8 {
                assert_eq!(
                    external_pin_offsets(lib, name, rot),
                    external_pin_offsets(canon_lib, canon_name, rot),
                    "{lib}:{name} rot {rot}"
                );
            }
        }
    }

    #[test]
    fn unowned_names_return_none() {
        for (lib, name) in [
            ("DIGITAL", "And2"),
            ("DIGITAL", "Seg7D"),
            ("DIGITAL", "TriState"),
            ("DIGITAL", "D"),
            ("ANALOG", "555"),
            ("ANALOG", "clock"),
            ("ANALOG", "sine"),
            ("CHIP", "74151"),
            ("FOO", "Tri"),
            ("", ""),
        ] {
            for rot in 0u8..8 {
                assert!(
                    external_pin_offsets(lib, name, rot).is_none(),
                    "{lib}:{name} must not be owned (rot {rot})"
                );
            }
        }
        assert!(builtin_pin_offsets(32, 0).is_none());
        assert!(builtin_base_pins(32).is_none());
    }
}
