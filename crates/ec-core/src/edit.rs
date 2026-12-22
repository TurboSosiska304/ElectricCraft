//! Schematic editing operations: creating, moving, rotating and deleting
//! components, drawing wires and re-routing affected connections.

use crate::catalog;
use crate::model::*;
use std::collections::HashMap;

/// Editing grid step in schematic units.
pub const GRID: i32 = 10;

fn snap_axis(v: i32) -> i32 {
    ((v as f32 / GRID as f32).round() as i32) * GRID
}

/// Snap a delta to the editing grid (used while dragging).
pub fn snap_delta(dx: i32, dy: i32) -> (i32, i32) {
    (snap_axis(dx), snap_axis(dy))
}

/// Snap an absolute point to the editing grid.
pub fn snap_point(p: Point) -> Point {
    Point::new(snap_axis(p.x), snap_axis(p.y))
}

/// EWB default rotation codes for newly placed parts.
pub fn default_rot(partnum: u32) -> u8 {
    match partnum {
        17 => 2,
        22 | 23 | 24 | 25 | 26 | 27 | 28 | 29 | 30 | 31 => 3,
        _ => 0,
    }
}

/// Base pin offsets used when the part is placed in the editor.
/// Prefers geometry recovered from real EWB files; falls back to reasonable
/// synthetic pinouts for parts never observed in the corpus.
pub fn editor_base_pins(partnum: u32) -> (u8, Vec<(u32, i32, i32)>) {
    let drot = default_rot(partnum);
    if let Some(pins) = catalog::pin_offsets(partnum, drot) {
        return (drot, pins.to_vec());
    }
    for pins in [
        crate::wave4_a::builtin_base_pins(partnum),
        crate::wave4_b::builtin_base_pins(partnum),
        crate::wave4_c::builtin_base_pins(partnum),
    ]
    .into_iter()
    .flatten()
    {
        return (drot, pins);
    }
    let pins: Vec<(u32, i32, i32)> = match partnum {
        // AC / DC current sources behave like voltage sources pin-wise
        7 | 10 => vec![(0, 0, 40), (1, 0, -20)],
        14 => vec![(0, -20, -10), (1, -20, 10), (2, 20, -10), (3, 20, 10)],
        16 | 18 | 19 | 21 => vec![(0, -20, 0), (1, 20, 0)],
        20 => vec![(0, -20, -10), (1, -20, 10), (2, 20, -10), (3, 20, 10)],
        26 | 27 | 30 | 31 => vec![(0, -10, -20), (1, 40, 20), (2, -20, 20), (3, 10, 20)],
        22..=31 => vec![(0, -20, 0), (1, 20, -20), (2, 20, 20)],
        32..=37 => vec![(0, -20, 0), (1, 20, 0)],
        _ => vec![(0, -20, 0), (1, 20, 0)],
    };
    (0, pins)
}

/// Rotate pin offsets by 90° (screen-clockwise around the component anchor).
pub fn rotate_offsets(pins: &[(u32, i32, i32)]) -> Vec<(u32, i32, i32)> {
    pins.iter().map(|&(p, dx, dy)| (p, -dy, dx)).collect()
}

/// Whether the editor's Rotate command may rotate `comp`.
///
/// Fixed-anchor built-ins (`Ground`, `Connector`, `Node`) and external cells
/// without rotatable symbol geometry stay put. Digital gates and the Wave 4
/// library cells have explicit 8-code rotation tables.
pub fn can_rotate(comp: &Component) -> bool {
    match &comp.kind {
        ElementKind::Builtin(pn) => !matches!(pn, 8 | 9 | 39),
        ElementKind::External { library, name } => {
            digital_pin_offsets(name).is_some()
                || crate::wave4_a::external_pin_offsets(library, name, 0).is_some()
                || crate::wave4_b::external_pin_offsets(library, name, 0).is_some()
                || crate::wave4_c::external_pin_offsets(library, name, 0).is_some()
        }
        _ => false,
    }
}

/// Default values, model units and model name for a newly placed built-in part.
pub fn part_defaults(partnum: u32) -> (Vec<f64>, Vec<i64>, &'static str) {
    let (v, u, m): (Vec<f64>, Vec<i64>, &'static str) = match partnum {
        0 => (vec![12.0, 60.0, 0.0, 0.0, 0.0], vec![2, 0, 0, 0, 0], ""),
        1 => (vec![1.0, 0.0, 0.0, 0.0, 0.0], vec![1, 0, 0, 0, 0], ""),
        2 => (vec![12.0, 0.0, 0.0], vec![2, 0, 0], ""),
        3 => (vec![1.0, 0.0, 0.0], vec![2, 0, 0], ""),
        4 => (vec![], vec![0], "ideal"),
        5 => (vec![], vec![0], "ideal"),
        6 => (vec![1.0, 0.0, 0.0], vec![0], ""),
        7 => (vec![1.0, 1.0, 0.0, 0.0, 0.0], vec![0, 1, 0, 0, 0], ""),
        8 => (vec![0.0], vec![0], ""),
        9 => (vec![0.0], vec![0], ""),
        10 => (vec![1.0, 0.0, 0.0], vec![2, 0, 0], ""),
        11 => (vec![], vec![0], "ideal"),
        12 => (vec![1.0, 0.0], vec![3, 0], ""),
        13 => (vec![1.0, 0.0], vec![2, 0], ""),
        14 => (vec![], vec![0], "ideal"),
        15 => (vec![], vec![0], "ideal"),
        16 => (vec![], vec![0], "ideal"),
        17 => (vec![], vec![0], "ideal"),
        18 => (vec![10.0, 25.0], vec![0], ""),
        19 => (vec![1.0], vec![0], ""),
        20 => (vec![0.001, 0.01, 0.005, 1e-06], vec![0], ""),
        21 => (vec![0.0, 1.0, 0.001, 0.0], vec![0], ""),
        22..=31 => (vec![], vec![0], "ideal"),
        32..=35 => (vec![1.0], vec![0], ""),
        36 | 37 => (vec![1.0, 0.0, 1.0, 1e12, 1.0], vec![0], ""),
        38 => (vec![32.0], vec![0], ""),
        39 => (vec![0.0], vec![0], ""),
        _ => (vec![], vec![], ""),
    };
    (v, u, m)
}

/// Build a new editor component with explicit, rotatable pin geometry.
pub fn make_component(partnum: u32, id: usize, position: Point, quarter_turns: u32) -> Component {
    let (base_rot, mut pins) = editor_base_pins(partnum);
    let fixed = matches!(partnum, 8 | 9 | 39);
    if !fixed {
        for _ in 0..(quarter_turns % 4) {
            pins = rotate_offsets(&pins);
        }
    }
    let rotation = if fixed || quarter_turns == 0 {
        base_rot
    } else {
        (quarter_turns % 4) as u8
    };
    let (values, model_units, model) = part_defaults(partnum);
    Component {
        id,
        kind: ElementKind::Builtin(partnum),
        ref_id: String::new(),
        position,
        rotation,
        pins: Some(pins),
        values,
        model_units,
        model_name: model.to_string(),
        label: None,
        status: 0,
        extra: Vec::new(),
    }
}


/// Upper bound of inputs a dynamic gate may grow to in the editor.
/// (`digital_gate_inputs` still parses larger suffixed names from EWB files.)
pub const MAX_GATE_INPUTS: u32 = 10;

/// Input count for combinational DIGITAL library cells (NOT, AND4, NAND3, ...).
pub fn digital_gate_inputs(name: &str) -> Option<(bool, usize)> {
    // returns (is_single_signal_gate, input_count); single-signal gates are NOT/BUF.
    let up = name.to_ascii_uppercase();
    match up.as_str() {
        "NOT" | "INV" | "INVERTER" | "BUF" | "BUFFER" => return Some((true, 1)),
        "XOR" | "XNOR" => return Some((false, 2)),
        _ => {}
    }
    for prefix in ["AND", "NAND", "OR", "NOR", "XOR", "XNOR"] {
        if let Some(rest) = up.strip_prefix(prefix) {
            // A bare gate name (`AND`, `NAND`, `OR`, ...) is the dynamic gate
            // with the default two inputs; suffixed names (`And3`, `NAND4`)
            // are the imported/expanded forms.
            if rest.is_empty() {
                return Some((false, 2));
            }
            if rest.chars().all(|c| c.is_ascii_digit()) {
                let n: usize = rest.parse().ok()?;
                if (2..=16).contains(&n) {
                    return Some((false, n));
                }
            }
        }
    }
    None
}

/// Standard pin offsets for DIGITAL library cells, recovered from EWB 5.12
/// wire geometry: inputs on the left (x = -20), output on the right (+40 or +20).
pub fn digital_pin_offsets(name: &str) -> Option<Vec<(u32, i32, i32)>> {
    let up = name.to_ascii_uppercase();
    match up.as_str() {
        "PROBER" | "PROBEB" | "PROBE" | "LOGICPROBE" => {
            return Some(vec![(0, 20, 0)]);
        }
        "VOLT" => return Some(vec![(0, 0, -20)]),
        // EWB library sequential blocks (JK / JK3 flip-flops and D flip-flop).
        "JK3" | "JK3N" | "JK3L" | "JK" => {
            return Some(vec![
                (0, -20, 20),
                (1, -20, 10),
                (2, -20, 0),
                (3, 10, 40),
                (4, 10, -20),
                (5, 40, 20),
                (6, 40, 0),
            ]);
        }
        "DN" => {
            // D flip-flop with set/reset terminals top and bottom.
            return Some(vec![
                (0, -20, 20),
                (1, -20, 0),
                (2, 10, 40),
                (3, 10, -20),
                (4, 40, 20),
                (5, 40, 0),
            ]);
        }
        "D" => {
            // Small D latch/flip-flop: D, clock on the left; Q, Q' on the right.
            return Some(vec![
                (0, -20, 20),
                (1, -20, 0),
                (2, 40, 20),
                (3, 40, 0),
            ]);
        }
        "SEG7D" => {
            return Some(vec![
                (0, 30, -20),
                (1, 20, -20),
                (2, 0, -20),
                (3, -10, -20),
            ]);
        }
        "AD" => {
            // 14-pin ADC/DAC block: 5 control pins left, 9 data pins right.
            let mut p = Vec::new();
            for i in 0..5 {
                p.push((i as u32, -20, 60 - i as i32 * 10));
            }
            for i in 0..9 {
                p.push((5 + i as u32, 70, 80 - i as i32 * 10));
            }
            return Some(p);
        }
        "DA" => {
            // 12-pin DAC block: 8 top pins, control left and right.
            let mut p = Vec::new();
            for i in 0..8 {
                p.push((i as u32, i as i32 * 10, 40));
            }
            p.push((8, -20, 20));
            p.push((9, -20, 0));
            p.push((10, 100, 20));
            p.push((11, 100, 0));
            return Some(p);
        }
        "VDA" => {
            // Video DAC: 8 data pins along the top, control left, output at pentagon tip.
            let mut p = Vec::new();
            for i in 0..8 {
                p.push((i as u32, i as i32 * 10, 40));
            }
            p.push((8, -20, 20));
            p.push((9, -20, 0));
            p.push((10, 100, 10));
            return Some(p);
        }
        "MONO" => {
            // Monostable: VCC/RT-CT/CT/A1/A2 left, Q right top, inverted W right lower.
            return Some(vec![
                (0, -20, 10),
                (1, -20, 0),
                (2, 70, 30),
                (3, 60, 10),
                (4, -20, 40),
                (5, -20, 30),
                (6, -20, 20),
            ]);
        }
        // EWB library arithmetic blocks (pin geometry recovered from the
        // wire routes of the lr3 lab files).
        "HA" => {
            // Half adder: A/B on the left, Sum/Carry on the right.
            return Some(vec![
                (0, -20, 20),
                (1, -20, 0),
                (2, 40, 20),
                (3, 40, 0),
            ]);
        }
        "FA" => {
            // Full adder: A/B left, Cin top, Sum right, Cout bottom.
            return Some(vec![
                (0, -20, 20),
                (1, -20, 0),
                (2, 10, 40),
                (3, 40, 10),
                (4, 10, -20),
            ]);
        }
        _ => {}
    }
    let (single, n) = digital_gate_inputs(&up)?;
    if single {
        let out_x = 20;
        return Some(vec![(0, -20, 0), (1, out_x, 0)]);
    }
    // The 6-input EWB gate cells use a symbol centre shifted 10 units upward
    // from the component anchor (observed for DIGITAL:Or6 in lr2).
    let center_y = if n == 6 { 10 } else { 0 };
    let mut pins = Vec::with_capacity(n + 1);
    for i in 0..n {
        let y = if n % 2 == 1 {
            (((n - 1) / 2) as i32 - i as i32) * 10
        } else {
            let half = n / 2;
            if i < half {
                (half - i) as i32 * 10
            } else {
                -((i - half + 1) as i32) * 10
            }
        };
        pins.push((i as u32, -20, y + center_y));
    }
    let out_x = if up.starts_with("OR") || up.starts_with("NOR") {
        30
    } else {
        40
    };
    pins.push((n as u32, out_x, center_y));
    Some(pins)
}

/// Pin geometry of external library blocks by library/name/rotation.
pub fn external_pin_offsets(
    library: &str,
    name: &str,
    rotation: u8,
) -> Option<Vec<(u32, i32, i32)>> {
    if library.eq_ignore_ascii_case("DIGITAL") {
        if name.eq_ignore_ascii_case("VOLT") && rotation & 7 == 6 {
            return Some(vec![(0, 0, 30)]);
        }
        if let Some(pins) = digital_pin_offsets(name) {
            return Some(
                pins.into_iter()
                    .map(|(p, dx, dy)| {
                        let (dx, dy) = orientation_transform(rotation, dx, dy);
                        (p, dx, dy)
                    })
                    .collect(),
            );
        }
        return crate::wave4_a::external_pin_offsets(library, name, rotation)
            .or_else(|| crate::wave4_b::external_pin_offsets(library, name, rotation))
            .or_else(|| crate::wave4_c::external_pin_offsets(library, name, rotation));
    }
    if library.eq_ignore_ascii_case("ANALOG") {
        if let Some(pins) = analog_pin_offsets(name, rotation) {
            return Some(pins);
        }
    }
    if library.eq_ignore_ascii_case("CHIP") {
        if let Some(pins) = chip_pin_offsets(name) {
            return Some(pins);
        }
    }
    crate::wave4_a::external_pin_offsets(library, name, rotation)
        .or_else(|| crate::wave4_b::external_pin_offsets(library, name, rotation))
        .or_else(|| crate::wave4_c::external_pin_offsets(library, name, rotation))
}

/// EWB library-cell rotation table (differs from the built-in helper for
/// mirror codes 2 and 6; verified against original EWB captures).
fn analog_rotate_offset(rot: u8, dx: i32, dy: i32) -> (i32, i32) {
    match rot & 7 {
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

fn rotated_analog_base(base: &[(u32, i32, i32)], rot: u8) -> Vec<(u32, i32, i32)> {
    base.iter()
        .map(|&(p, dx, dy)| {
            let (x, y) = analog_rotate_offset(rot, dx, dy);
            (p, x, y)
        })
        .collect()
}

fn analog_pin_offsets(name: &str, rotation: u8) -> Option<Vec<(u32, i32, i32)>> {
    let up = name.to_ascii_uppercase();
    let rot = rotation & 7;
    match up.as_str() {
        "555" => Some(vec![
            (0, -20, 30),
            (1, -20, 20),
            (2, -20, 10),
            (3, -20, 0),
            (4, 70, 0),
            (5, 70, 10),
            (6, 70, 20),
            (7, 70, 30),
        ]),
        "BEEPER" => Some(vec![(0, -20, 10), (1, -20, -10)]),
        "OPAMP" => match rot {
            0 => Some(vec![
                (0, -20, 10),
                (1, -20, 30),
                (2, 20, 50),
                (3, 20, -10),
                (4, 50, 20),
            ]),
            4 => Some(vec![
                (0, -20, 30),
                (1, -20, 10),
                (2, 20, -10),
                (3, 20, 50),
                (4, 50, 20),
            ]),
            _ => None,
        },
        "POT" => match rot {
            0 => Some(vec![(0, -20, -10), (1, 40, -10), (2, 20, 10)]),
            1 => Some(vec![(0, 10, -20), (1, 10, 40), (2, -10, 20)]),
            4 => Some(vec![(0, -20, 10), (1, 40, 10), (2, 20, -10)]),
            5 => Some(vec![(0, -20, -20), (1, 10, -20), (2, -10, 0)]),
            6 => Some(vec![(0, 40, 10), (1, -20, 10), (2, 0, -10)]),
            7 => Some(vec![(0, -10, 40), (1, -10, -20), (2, 10, 0)]),
            _ => None,
        },
        "POLCAP" => Some(rotated_analog_base(&[(0, -20, 0), (1, 20, 0)], rot)),
        "FWB" => Some(vec![
            (0, -20, 10),
            (1, 10, -20),
            (2, 40, 10),
            (3, 10, 40),
        ]),
        "POLY" => Some(vec![
            (0, -20, 40),
            (1, -20, 30),
            (2, -20, 20),
            (3, -20, 10),
            (4, -20, 0),
            (5, -20, -10),
            (6, 60, 30),
            (7, 60, 0),
        ]),
        "MULT" => match rot {
            0 => Some(vec![(0, -20, 30), (1, -20, 0), (2, 60, 0)]),
            6 => Some(vec![(0, 60, -10), (1, 60, 20), (2, -20, 20)]),
            _ => None,
        },
        "DIAC" => Some(rotated_analog_base(&[(0, -20, 10), (1, 20, 10)], rot)),
        "TRIAC" => Some(rotated_analog_base(
            &[(0, -20, 10), (1, 20, 10), (2, 20, -10)],
            rot,
        )),
        "SCR" => Some(rotated_analog_base(
            &[(0, -20, 0), (1, 20, 0), (2, 20, -10)],
            rot,
        )),
        "DBAR" => Some(vec![(0, -20, -10), (1, 40, -10)]),
        "LOTRA" | "TRANS" => match rot {
            0 => Some(vec![(0, -20, 30), (1, -20, 0), (2, 100, 30), (3, 100, 0)]),
            1 => Some(vec![(0, -2, -20), (1, 28, -20), (2, -2, 100), (3, 28, 100)]),
            2 => Some(vec![(0, 100, 30), (1, 100, 0), (2, -20, 30), (3, -20, 0)]),
            3 => Some(vec![(0, 28, -20), (1, -2, -20), (2, 28, 100), (3, -2, 100)]),
            4 => Some(vec![(0, -20, 0), (1, -20, 30), (2, 100, 0), (3, 100, 30)]),
            5 => Some(vec![(0, -2, 100), (1, 28, 100), (2, -2, -20), (3, 28, -20)]),
            6 => Some(vec![(0, 100, 0), (1, 100, 30), (2, -20, 0), (3, -20, 30)]),
            _ => Some(vec![(0, 28, 100), (1, -2, 100), (2, 28, -20), (3, -2, -20)]),
        },
        "AM" => Some(rotated_analog_base(&[(0, 0, 40), (1, 0, -20)], rot)),
        "VARL" => match rot {
            0 => Some(vec![(0, -20, -10), (1, 40, -10)]),
            1 => Some(vec![(0, -2, -20), (1, -2, 40)]),
            2 => Some(vec![(0, 40, -10), (1, -20, -10)]),
            3 => Some(vec![(0, -12, -20), (1, -12, 40)]),
            4 => Some(vec![(0, -20, 0), (1, 40, 0)]),
            5 => Some(vec![(0, -2, 40), (1, -2, -20)]),
            6 => Some(vec![(0, 40, 0), (1, -20, 0)]),
            _ => Some(vec![(0, -12, 40), (1, -12, -20)]),
        },
        "BAR" => {
            let mut p = Vec::new();
            for i in 0..10u32 {
                p.push((i, -20, 80 - i as i32 * 10));
            }
            for i in 0..10u32 {
                p.push((10 + i, 40, 80 - i as i32 * 10));
            }
            Some(p)
        }
        _ => None,
    }
}

fn chip_pin_offsets(name: &str) -> Option<Vec<(u32, i32, i32)>> {
    let up = name.to_ascii_uppercase();
    match up.as_str() {
        "COUNT" => Some(vec![
            (0, -20, 100),
            (1, -20, 80),
            (2, -20, 60),
            (3, -20, 40),
            (4, 160, 100),
            (5, 160, 80),
            (6, 160, 60),
            (7, 160, 40),
        ]),
        "74151" => Some(vec![
            (0, 160, 180),
            (1, -20, 60),
            (2, 160, 40),
            (3, 160, 60),
            (4, 160, 80),
            (5, -20, 120),
            (6, -20, 140),
            (7, -20, 160),
            (8, -20, 180),
            (9, 160, 160),
            (10, 160, 140),
            (11, 160, 120),
            (12, 160, 100),
            (13, -20, 100),
        ]),
        "74181" => {
            let mut p = Vec::new();
            for i in 0..12u32 {
                p.push((i, -20, 260 - i as i32 * 20));
            }
            for i in 0..12u32 {
                p.push((12 + i, 180, 40 + i as i32 * 20));
            }
            Some(p)
        }
        "7493" => Some(vec![
            (0, -30, 80),
            (1, -20, 140),
            (2, -20, 120),
            (3, 160, 160),
            (4, -20, 160),
            (5, 160, 120),
            (6, 160, 60),
            (7, 160, 40),
            (8, 160, 100),
        ]),
        _ => None,
    }
}

/// Pin geometry of the standard EWB virtual instruments that expose digital pins.
pub fn instrument_pin_offsets(partnum: u32, pin: u32) -> Option<(i32, i32)> {
    match partnum {
        2 => match pin {
            0 => Some((-10, -14)),
            1 => Some((10, -14)),
            2 => Some((30, -14)),
            _ => None,
        },
        3 => match pin {
            0 => Some((-10, -12)),
            1 => Some((10, -12)),
            _ => None,
        },
        4 => match pin {
            0 => Some((30, -15)),
            1 => Some((40, -15)),
            2 => Some((50, -5)),
            3 => Some((50, 5)),
            _ => None,
        },
        5 => match pin {
            0 => Some((30, -15)),
            1 => Some((40, -15)),
            2 => Some((60, -15)),
            3 => Some((70, -15)),
            _ => None,
        },
        6 => {
            // Word Generator: 16 data outputs along the bottom plus the
            // extra trigger input (pin 16) on the right side.
            if pin < 16 {
                Some((150 - 10 * pin as i32, -15))
            } else if pin == 16 {
                Some((160, -5))
            } else {
                None
            }
        }
        7 => {
            // Logic Analyzer: inputs down the left side.
            if pin < 16 {
                Some((-10, 145 - 10 * pin as i32))
            } else {
                None
            }
        }
        _ => None,
    }
}

pub fn make_external(library: &str, name: &str, id: usize, position: Point) -> Component {
    // External DIGITAL geometry is derived from the library name plus the
    // component orientation code (rotation/reflection), so no fixed per-pin
    // offsets are stored here.
    Component {
        id,
        kind: ElementKind::External {
            library: library.to_string(),
            name: name.to_string(),
        },
        ref_id: String::new(),
        position,
        rotation: 0,
        pins: None,
        values: Vec::new(),
        model_units: vec![0],
        model_name: "ideal".to_string(),
        label: None,
        status: 0,
        extra: Vec::new(),
    }
}

impl Component {
    /// Effective pin offsets (explicit editor geometry or the imported table).
    pub fn effective_pins(&self) -> Vec<(u32, i32, i32)> {
        if let Some(p) = &self.pins {
            return p.clone();
        }
        if let Some(pn) = self.part_num() {
            if let Some(p) = catalog::pin_offsets(pn, self.rotation) {
                return p.to_vec();
            }
        }
        Vec::new()
    }
}

impl Schematic {
    /// All pins of a component with absolute positions.
    pub fn component_pins(&self, id: usize) -> Vec<(u32, Point)> {
        let Some(c) = self.components.get(id) else {
            return Vec::new();
        };
        let mut map: std::collections::BTreeMap<u32, Point> = std::collections::BTreeMap::new();
        for (p, dx, dy) in c.known_pins().unwrap_or_default() {
            map.insert(p, c.position.offset(dx, dy));
        }
        for (&(el, pin), p) in &self.derived_pins {
            if el == id {
                map.entry(pin).or_insert(*p);
            }
        }
        let out: Vec<(u32, Point)> = map.into_iter().collect();
        out
    }

    /// Next free reference designator for a built-in part kind.
    pub fn next_ref_id(&self, partnum: u32) -> String {
        if partnum == 8 {
            return "0".into();
        }
        let prefix = catalog::part_info(partnum)
            .map(|p| p.ref_prefix)
            .unwrap_or("");
        if prefix.is_empty() {
            // Node / junction markers use plain numbers in EWB files.
            let max = self
                .components
                .iter()
                .filter_map(|c| c.ref_id.parse::<i64>().ok())
                .max()
                .unwrap_or(0);
            return (max + 1).to_string();
        }
        let mut max = 0i64;
        for c in &self.components {
            if let Some(rest) = c.ref_id.strip_prefix(prefix) {
                if !rest.is_empty() && rest.chars().all(|ch| ch.is_ascii_digit()) {
                    if let Ok(n) = rest.parse::<i64>() {
                        max = max.max(n);
                    }
                }
            }
        }
        format!("{prefix}{}", max + 1)
    }

    /// Add a new built-in component to the schematic.
    pub fn add_builtin(&mut self, partnum: u32, position: Point, quarter_turns: u32) -> usize {
        let id = self.components.len();
        let mut comp = make_component(partnum, id, position, quarter_turns);
        comp.ref_id = self.next_ref_id(partnum);
        self.components.push(comp);
        id
    }

    /// Next free reference designator with an arbitrary prefix (e.g. "U").
    pub fn next_ref_prefix(&self, prefix: &str) -> String {
        let mut max = 0i64;
        for c in &self.components {
            if let Some(rest) = c.ref_id.strip_prefix(prefix) {
                if !rest.is_empty() && rest.chars().all(|ch| ch.is_ascii_digit()) {
                    if let Ok(n) = rest.parse::<i64>() {
                        max = max.max(n);
                    }
                }
            }
        }
        format!("{prefix}{}", max + 1)
    }

    /// Add a DIGITAL library cell (or other external library block) at a position.
    pub fn add_external(&mut self, library: &str, name: &str, position: Point) -> usize {
        let id = self.components.len();
        let mut comp = make_external(library, name, id, position);
        comp.ref_id = self.next_ref_prefix("U");
        self.components.push(comp);
        id
    }

    /// Add a virtual instrument at the given anchor position.
    pub fn add_instrument(&mut self, partnum: u32, position: Point) -> usize {
        let id = self.components.len();
        let name = catalog::instrument_name(partnum);
        self.components.push(Component {
            id,
            kind: ElementKind::Instrument(partnum),
            ref_id: name.to_string(),
            position,
            rotation: 0,
            pins: None,
            values: Vec::new(),
            model_units: Vec::new(),
            model_name: String::new(),
            label: None,
            status: 0,
            extra: Vec::new(),
        });
        id
    }

    /// Remove a component along with all wires attached to it.
    pub fn remove_component(&mut self, id: usize) {
        if id >= self.components.len() {
            return;
        }
        self.components.remove(id);
        for (i, c) in self.components.iter_mut().enumerate() {
            c.id = i;
        }
        self.wires
            .retain(|w| w.from.element != id && w.to.element != id);
        for w in &mut self.wires {
            if w.from.element > id {
                w.from.element -= 1;
            }
            if w.to.element > id {
                w.to.element -= 1;
            }
        }
        let old = std::mem::take(&mut self.derived_pins);
        let mut new_map = HashMap::new();
        for ((el, pin), p) in old {
            if el == id {
                continue;
            }
            let e = if el > id { el - 1 } else { el };
            new_map.insert((e, pin), p);
        }
        self.derived_pins = new_map;
    }

    /// Remove a wire by index.
    pub fn remove_wire(&mut self, index: usize) {
        if index < self.wires.len() {
            self.wires.remove(index);
        }
    }

    /// Move a component by (dx, dy) and shift its derived pins.
    pub fn translate_component(&mut self, id: usize, dx: i32, dy: i32) {
        if dx == 0 && dy == 0 {
            return;
        }
        if let Some(c) = self.components.get_mut(id) {
            c.position.x += dx;
            c.position.y += dy;
        }
        for ((el, _pin), p) in self.derived_pins.iter_mut() {
            if *el == id {
                p.x += dx;
                p.y += dy;
            }
        }
        self.reroute_wires_touching(&[id]);
    }

    /// Recompute wire routes for every wire attached to one of `ids`.
    pub fn reroute_wires_touching(&mut self, ids: &[usize]) {
        let mut updates: Vec<(usize, Option<Vec<(u8, i32)>>)> = Vec::new();
        for (i, w) in self.wires.iter().enumerate() {
            if ids.contains(&w.from.element) || ids.contains(&w.to.element) {
                let pa = w
                    .free_from
                    .or_else(|| self.pin_position(w.from.element, w.from.pin));
                let pb = w
                    .free_to
                    .or_else(|| self.pin_position(w.to.element, w.to.pin));
                let segs = match (pa, pb) {
                    (Some(a), Some(b)) if a != b => Some(auto_route(a, b)),
                    _ => w.segments.clone(),
                };
                updates.push((i, segs));
            }
        }
        for (i, segs) in updates {
            if let Some(w) = self.wires.get_mut(i) {
                w.segments = segs;
            }
        }
    }

    /// Rotate a component by 90° around its anchor and re-route attached wires.
    pub fn rotate_component(&mut self, id: usize) {
        let Some(comp) = self.components.get(id).cloned() else {
            return;
        };
        if !can_rotate(&comp) {
            return;
        }
        match &comp.kind {
            ElementKind::Builtin(pn) => {
                let base: Vec<(u32, i32, i32)> = if let Some(p) = &comp.pins {
                    p.clone()
                } else if let Some(p) = catalog::pin_offsets(*pn, comp.rotation) {
                    p.to_vec()
                } else {
                    editor_base_pins(*pn).1
                };
                let new_pins = rotate_offsets(&base);
                if let Some(c) = self.components.get_mut(id) {
                    c.pins = Some(new_pins);
                    c.rotation = (c.rotation + 1) % 8;
                }
            }
            ElementKind::External { .. } => {
                if let Some(c) = self.components.get_mut(id) {
                    c.rotation = (c.rotation + 1) % 8;
                }
            }
            _ => return,
        }
        self.reroute_wires_touching(&[id]);
    }

    /// Number of inputs of a DIGITAL gate component, if it is a combinational
    /// gate that can grow dynamically.
    pub fn gate_input_count(comp: &Component) -> Option<u32> {
        let ElementKind::External { library, name } = &comp.kind else {
            return None;
        };
        if !library.eq_ignore_ascii_case("DIGITAL") {
            return None;
        }
        let (single, n) = digital_gate_inputs(name)?;
        if single {
            None
        } else {
            Some(n as u32)
        }
    }

    /// Add one more input pin to a dynamic DIGITAL gate (`And2` -> `And3`,
    /// `AND` -> `AND3`). Existing wires keep their input pins; a wire on the
    /// old output pin is moved to the new output pin. Returns the pin number of
    /// the freshly added input.
    pub fn expand_gate_inputs(&mut self, id: usize) -> Option<u32> {
        let comp = self.components.get(id)?.clone();
        let old_n = Self::gate_input_count(&comp)?;
        if old_n >= MAX_GATE_INPUTS {
            return None;
        }
        let ElementKind::External { name, .. } = &comp.kind else {
            return None;
        };
        let prefix = name.trim_end_matches(|c: char| c.is_ascii_digit());
        let prefix = if prefix.is_empty() { name.as_str() } else { prefix };
        let new_name = format!("{prefix}{}", old_n + 1);
        if let Some(c) = self.components.get_mut(id) {
            if let ElementKind::External { name, .. } = &mut c.kind {
                *name = new_name;
            }
        }
        let old_output = old_n;
        let new_output = old_n + 1;
        for w in &mut self.wires {
            if w.from.element == id && w.from.pin == old_output {
                w.from.pin = new_output;
            }
            if w.to.element == id && w.to.pin == old_output {
                w.to.pin = new_output;
            }
        }
        self.reroute_wires_touching(&[id]);
        // The old output pin number is now the new input pin.
        Some(old_output)
    }

    /// Replace the route of wire `index` with an orthogonal polyline.
    pub fn set_wire_points(&mut self, index: usize, points: &[Point]) -> bool {
        let Some(wire) = self.wires.get(index) else {
            return false;
        };
        let Some(start) = wire
            .free_from
            .or_else(|| self.pin_position(wire.from.element, wire.from.pin))
        else {
            return false;
        };
        let mut pts: Vec<Point> = points.to_vec();
        if pts.first() != Some(&start) {
            if pts.is_empty() || pts[0] != start {
                pts.insert(0, start);
            }
        }
        let pts = simplify_wire_points(&pts);
        if pts.len() < 2 {
            return false;
        }
        let mut segs: Vec<(u8, i32)> = Vec::new();
        for pair in pts.windows(2) {
            let dx = pair[1].x - pair[0].x;
            let dy = pair[1].y - pair[0].y;
            if dx != 0 && dy != 0 {
                return false;
            }
            let d = if dx > 0 {
                1u8
            } else if dx < 0 {
                4u8
            } else if dy > 0 {
                2u8
            } else {
                8u8
            };
            let n = dx.abs() + dy.abs();
            if n > 0 {
                segs.push((d, n));
            }
        }
        if segs.is_empty() {
            return false;
        }
        let last = pts.last().copied();
        let w = &mut self.wires[index];
        w.segments = Some(segs);
        if w.free_to.is_some() {
            // Dragging a segment of a wire with a detached far end keeps that
            // free endpoint attached to the moved route's last point.
            if let Some(p) = last {
                w.free_to = Some(p);
            }
        }
        true
    }

    /// Shift one straight segment of a wire route perpendicular to itself.
    /// `points` is the full polyline (endpoints included); `seg` is the segment
    /// index; `delta` is the signed world offset (positive = +x for vertical
    /// segments, +y for horizontal segments).
    pub fn shift_wire_segment(&mut self, index: usize, seg: usize, delta: i32) -> bool {
        let Some(w) = self.wires.get(index) else {
            return false;
        };
        let pts = self.wire_points(w);
        let moved = move_polyline_segment(&pts, seg, delta);
        if moved == pts {
            return false;
        }
        self.set_wire_points(index, &moved)
    }

    /// Recompute a wire's route from its two current ends (pins or free points).
    fn recompute_wire_route(&mut self, index: usize) {
        let Some(w) = self.wires.get(index).cloned() else {
            return;
        };
        let pa = w
            .free_from
            .or_else(|| self.pin_position(w.from.element, w.from.pin));
        let pb = w
            .free_to
            .or_else(|| self.pin_position(w.to.element, w.to.pin));
        let segs = match (pa, pb) {
            (Some(a), Some(b)) if a != b => Some(auto_route(a, b)),
            _ => None,
        };
        if let Some(wm) = self.wires.get_mut(index) {
            wm.segments = segs;
        }
    }

    /// Detach one side of a wire and move its free end to `pos` (keeping the
    /// wire itself). `from_side` selects the `from` end, otherwise the `to` end.
    pub fn set_wire_end_free(&mut self, index: usize, from_side: bool, pos: Point) -> bool {
        if index >= self.wires.len() {
            return false;
        }
        let wm = &mut self.wires[index];
        if from_side {
            wm.free_from = Some(pos);
        } else {
            wm.free_to = Some(pos);
        }
        self.recompute_wire_route(index);
        true
    }

    /// Attach a free wire end back to a component pin (and route to it).
    pub fn set_wire_end_pin(&mut self, index: usize, from_side: bool, ep: Endpoint) -> bool {
        if self.pin_position(ep.element, ep.pin).is_none() {
            return false;
        }
        let Some(w) = self.wires.get(index) else {
            return false;
        };
        // Do not connect a wire end to the pin already used by its other end.
        if from_side && w.free_to.is_none() && w.to == ep {
            return false;
        }
        if !from_side && w.free_from.is_none() && w.from == ep {
            return false;
        }
        let Some(wm) = self.wires.get_mut(index) else {
            return false;
        };
        if from_side {
            wm.from = ep;
            wm.free_from = None;
        } else {
            wm.to = ep;
            wm.free_to = None;
        }
        self.recompute_wire_route(index);
        true
    }

    /// Remove a component but keep every attached wire as a dangling wire
    /// (the side(s) that touched the component become free endpoints at their
    /// old pin coordinates). Returns the number of detached wire ends.
    pub fn remove_component_detach_wires(&mut self, id: usize) -> usize {
        if id >= self.components.len() {
            return 0;
        }
        let mut detached = 0usize;
        let all_points: Vec<Vec<Point>> = self
            .wires
            .iter()
            .map(|w| self.wire_points(w))
            .collect();
        let comp = self.components.get(id).cloned();
        let pin_pos = |pin: u32| comp.as_ref().and_then(|c| c.pin_position(pin));
        for (wi, w) in self.wires.iter_mut().enumerate() {
            let from_hit = w.free_from.is_none() && w.from.element == id;
            let to_hit = w.free_to.is_none() && w.to.element == id;
            if !from_hit && !to_hit {
                continue;
            }
            let pts = &all_points[wi];
            if from_hit {
                let p = pts.first().copied().or_else(|| pin_pos(w.from.pin));
                if let Some(p) = p {
                    w.free_from = Some(p);
                    detached += 1;
                }
            }
            if to_hit {
                let p = pts.last().copied().or_else(|| pin_pos(w.to.pin));
                if let Some(p) = p {
                    w.free_to = Some(p);
                    detached += 1;
                }
            }
        }
        // Rebuild endpoint indices and derived pins while detaching hits.
        for w in &mut self.wires {
            if w.free_from.is_none() {
                if w.from.element > id {
                    w.from.element -= 1;
                }
            }
            if w.free_to.is_none() {
                if w.to.element > id {
                    w.to.element -= 1;
                }
            }
            // Free ends no longer reference a component; keep a harmless stub.
            if w.free_from.is_some() {
                w.from = Endpoint { element: 0, pin: 0 };
            }
            if w.free_to.is_some() {
                w.to = Endpoint { element: 0, pin: 0 };
            }
        }
        self.components.remove(id);
        for (i, c) in self.components.iter_mut().enumerate() {
            c.id = i;
        }
        let old = std::mem::take(&mut self.derived_pins);
        let mut new_map = HashMap::new();
        for ((el, pin), p) in old {
            if el == id {
                continue;
            }
            let e = if el > id { el - 1 } else { el };
            new_map.insert((e, pin), p);
        }
        self.derived_pins = new_map;
        detached
    }

    /// Create a wire between two pins, auto-routing it if both pins are known.
    pub fn add_wire(&mut self, from: Endpoint, to: Endpoint) -> usize {
        let pa = self.pin_position(from.element, from.pin);
        let pb = self.pin_position(to.element, to.pin);
        let segments = match (pa, pb) {
            (Some(a), Some(b)) if a != b => Some(auto_route(a, b)),
            _ => None,
        };
        let index = self.wires.len();
        self.wires.push(Wire {
            from,
            to,
            free_from: None,
            free_to: None,
            segments,
            color: 0,
            custom_color: None,
            wire_id: 0,
            node: "0".to_string(),
            x_factor: 1.0,
            y_factor: 1.0,
        });
        index
    }

    /// Copy a single component into a reusable clipboard fragment.
    pub fn copy_component_fragment(&self, id: usize) -> Option<SchematicFragment> {
        let comp = self.components.get(id)?.clone();
        Some(SchematicFragment {
            components: vec![comp],
            wires: Vec::new(),
        })
    }

    /// Copy a wire together with both endpoint components into a fragment.
    /// Endpoints that are detached or reference missing elements are skipped.
    pub fn copy_wire_fragment(&self, wire_index: usize) -> Option<SchematicFragment> {
        let wire = self.wires.get(wire_index)?.clone();
        if wire.is_detached() {
            return None;
        }
        let mut ids = vec![wire.from.element, wire.to.element];
        ids.sort_unstable();
        ids.dedup();
        let mut components = Vec::new();
        for id in ids {
            components.push(self.components.get(id)?.clone());
        }
        Some(SchematicFragment {
            components,
            wires: vec![wire],
        })
    }

    /// Copy an arbitrary selection of components and wires into one clipboard
    /// fragment. Selected wires pull in both endpoint components (detached wires
    /// are skipped); wires whose both endpoints are selected components are
    /// included automatically.
    pub fn copy_selection_fragment(
        &self,
        component_ids: &[usize],
        wire_ids: &[usize],
    ) -> Option<SchematicFragment> {
        use std::collections::BTreeSet;
        let mut base: BTreeSet<usize> = component_ids
            .iter()
            .copied()
            .filter(|&id| id < self.components.len())
            .collect();
        if base.is_empty() && wire_ids.is_empty() {
            return None;
        }
        let mut wires: Vec<Wire> = Vec::new();
        let mut wire_seen: BTreeSet<usize> = BTreeSet::new();
        for &wi in wire_ids {
            if let Some(w) = self.wires.get(wi) {
                if w.is_detached() {
                    continue;
                }
                if base.contains(&w.from.element) && base.contains(&w.to.element) {
                    if wire_seen.insert(wi) {
                        wires.push(w.clone());
                    }
                } else {
                    base.insert(w.from.element);
                    base.insert(w.to.element);
                    if wire_seen.insert(wi) {
                        wires.push(w.clone());
                    }
                }
            }
        }
        // Wires connecting two selected components belong to the copied subcircuit.
        let original_base: BTreeSet<usize> = component_ids
            .iter()
            .copied()
            .filter(|id| base.contains(id))
            .collect();
        for (wi, w) in self.wires.iter().enumerate() {
            if w.is_detached() || wire_seen.contains(&wi) {
                continue;
            }
            if original_base.contains(&w.from.element) && original_base.contains(&w.to.element) {
                base.insert(w.from.element);
                base.insert(w.to.element);
                wire_seen.insert(wi);
                wires.push(w.clone());
            }
        }
        let components: Vec<Component> = base
            .into_iter()
            .filter_map(|id| self.components.get(id).cloned())
            .collect();
        if components.is_empty() {
            return None;
        }
        Some(SchematicFragment { components, wires })
    }

    /// Paste a fragment shifted by `offset` (schematic units). Components get
    /// fresh sequential ids and reference designators, wires are remapped to
    /// the new elements and detached endpoints shift together with them.
    /// Returns the new component ids in fragment order.
    pub fn paste_fragment(&mut self, fragment: &SchematicFragment, offset: Point) -> Vec<usize> {
        let mut id_map: HashMap<usize, usize> = HashMap::new();
        let mut new_ids = Vec::with_capacity(fragment.components.len());
        for orig in &fragment.components {
            let new_id = self.components.len();
            let mut comp = orig.clone();
            comp.id = new_id;
            comp.position = comp.position.offset(offset.x, offset.y);
            comp.ref_id = self.next_fragment_ref_id(&comp);
            self.components.push(comp);
            id_map.insert(orig.id, new_id);
            new_ids.push(new_id);
        }
        for wire in &fragment.wires {
            let (Some(&from_el), Some(&to_el)) = (
                id_map.get(&wire.from.element),
                id_map.get(&wire.to.element),
            ) else {
                continue;
            };
            let mut nw = wire.clone();
            nw.from.element = from_el;
            nw.to.element = to_el;
            if let Some(p) = nw.free_from {
                nw.free_from = Some(p.offset(offset.x, offset.y));
            }
            if let Some(p) = nw.free_to {
                nw.free_to = Some(p.offset(offset.x, offset.y));
            }
            self.wires.push(nw);
        }
        new_ids
    }

    fn next_fragment_ref_id(&self, comp: &Component) -> String {
        match &comp.kind {
            ElementKind::Builtin(pn) => self.next_ref_id(*pn),
            ElementKind::External { .. } => {
                let prefix: String = comp
                    .ref_id
                    .chars()
                    .take_while(|ch| ch.is_ascii_alphabetic())
                    .collect();
                self.next_ref_prefix(if prefix.is_empty() { "U" } else { &prefix })
            }
            ElementKind::Instrument(_) | ElementKind::Macro { .. } => comp.ref_id.clone(),
        }
    }
}

/// A reusable clipboard fragment (components and the wires between them).
#[derive(Debug, Clone, PartialEq)]
pub struct SchematicFragment {
    pub components: Vec<Component>,
    pub wires: Vec<Wire>,
}

/// Remove duplicate / collinear interior points from an orthogonal polyline.
pub fn simplify_wire_points(points: &[Point]) -> Vec<Point> {
    let mut pts: Vec<Point> = Vec::new();
    for &p in points {
        if pts.last() == Some(&p) {
            continue;
        }
        if pts.len() >= 2 {
            let a = pts[pts.len() - 2];
            let b = pts[pts.len() - 1];
            let collinear = (a.x == b.x && b.x == p.x) || (a.y == b.y && b.y == p.y);
            if collinear {
                // Remove the middle point but make sure the path still goes
                // through it (monotonic) — if it doubles back keep the corner.
                let monotonic = if a.x == b.x {
                    (b.y - a.y) * (p.y - b.y) >= 0
                } else {
                    (b.x - a.x) * (p.x - b.x) >= 0
                };
                if monotonic {
                    pts.pop();
                }
            }
        }
        pts.push(p);
    }
    // A back-and-forth collinear pair can remain; drop zero-length segments.
    pts.dedup();
    pts
}

/// Move segment `seg` (between `points[seg]` and `points[seg+1]`)
/// perpendicular to its orientation while keeping both wire endpoints fixed.
pub fn move_polyline_segment(points: &[Point], seg: usize, delta: i32) -> Vec<Point> {
    if points.len() < 2 || seg + 1 >= points.len() || delta == 0 {
        return points.to_vec();
    }
    let n = points.len();
    let a = points[seg];
    let b = points[seg + 1];
    let horizontal = a.y == b.y;
    let vertical = a.x == b.x;
    if !horizontal && !vertical {
        return points.to_vec();
    }
    let mut out: Vec<Point> = Vec::new();
    if horizontal && !vertical {
        let y = a.y + delta;
        if seg == 0 {
            out.push(a); // start pin stays put
            out.push(Point::new(a.x, y));
            out.push(Point::new(b.x, y));
            if seg + 1 == n - 1 {
                out.push(b); // end pin stays put
            } else {
                out.extend_from_slice(&points[seg + 2..]);
            }
        } else {
            out.extend_from_slice(&points[..seg]);
            out.push(Point::new(a.x, y));
            if seg + 1 == n - 1 {
                out.push(Point::new(b.x, y));
                out.push(b); // end pin stays put
            } else {
                out.push(Point::new(b.x, y));
                out.extend_from_slice(&points[seg + 2..]);
            }
        }
    } else if vertical && !horizontal {
        let x = a.x + delta;
        if seg == 0 {
            out.push(a);
            out.push(Point::new(x, a.y));
            out.push(Point::new(x, b.y));
            if seg + 1 == n - 1 {
                out.push(b);
            } else {
                out.extend_from_slice(&points[seg + 2..]);
            }
        } else {
            out.extend_from_slice(&points[..seg]);
            out.push(Point::new(x, a.y));
            if seg + 1 == n - 1 {
                out.push(Point::new(x, b.y));
                out.push(b);
            } else {
                out.push(Point::new(x, b.y));
                out.extend_from_slice(&points[seg + 2..]);
            }
        }
    } else {
        return points.to_vec();
    }
    simplify_wire_points(&out)
}
