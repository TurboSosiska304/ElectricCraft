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
        22 => 3,
        28 => 3,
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
    let pins: Vec<(u32, i32, i32)> = match partnum {
        // AC / DC current sources behave like voltage sources pin-wise
        7 | 10 => vec![(0, 0, 40), (1, 0, -20)],
        14 => vec![(0, -20, -10), (1, -20, 10), (2, 20, -10), (3, 20, 10)],
        16 | 18 | 19 | 21 => vec![(0, -20, 0), (1, 20, 0)],
        20 => vec![(0, -20, -10), (1, -20, 10), (2, 20, -10), (3, 20, 10)],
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
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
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
        _ => {}
    }
    let (single, n) = digital_gate_inputs(&up)?;
    if single {
        let out_x = 20;
        return Some(vec![(0, -20, 0), (1, out_x, 0)]);
    }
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
        pins.push((i as u32, -20, y));
    }
    let out_x = if up.starts_with("OR") || up.starts_with("NOR") {
        30
    } else {
        40
    };
    pins.push((n as u32, out_x, 0));
    Some(pins)
}

/// Pin geometry of the standard EWB virtual instruments that expose digital pins.
pub fn instrument_pin_offsets(partnum: u32, pin: u32) -> Option<(i32, i32)> {
    match partnum {
        6 => {
            // Word Generator: outputs along the right side.
            if pin < 16 {
                Some((150 - 10 * pin as i32, -15))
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
    let pins = if library.eq_ignore_ascii_case("DIGITAL") {
        digital_pin_offsets(name)
    } else {
        None
    };
    Component {
        id,
        kind: ElementKind::External {
            library: library.to_string(),
            name: name.to_string(),
        },
        ref_id: String::new(),
        position,
        rotation: 0,
        pins,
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
        let mut out: Vec<(u32, Point)> = c
            .effective_pins()
            .into_iter()
            .map(|(p, dx, dy)| (p, c.position.offset(dx, dy)))
            .collect();
        if out.is_empty() {
            for (&(el, pin), p) in &self.derived_pins {
                if el == id {
                    out.push((pin, *p));
                }
            }
        }
        out.sort_by_key(|(p, _)| *p);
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
                let pa = self.pin_position(w.from.element, w.from.pin);
                let pb = self.pin_position(w.to.element, w.to.pin);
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
        let ElementKind::Builtin(pn) = comp.kind else {
            return;
        };
        if matches!(pn, 8 | 9 | 39) {
            return;
        }
        let base: Vec<(u32, i32, i32)> = if let Some(p) = &comp.pins {
            p.clone()
        } else if let Some(p) = catalog::pin_offsets(pn, comp.rotation) {
            p.to_vec()
        } else {
            editor_base_pins(pn).1
        };
        let new_pins = rotate_offsets(&base);
        if let Some(c) = self.components.get_mut(id) {
            c.pins = Some(new_pins);
            c.rotation = (c.rotation + 1) % 8;
        }
        self.reroute_wires_touching(&[id]);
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
}
