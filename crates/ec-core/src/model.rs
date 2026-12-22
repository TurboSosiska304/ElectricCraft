//! Technology independent schematic model used by the editor, importer and simulator.

use crate::catalog;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
    pub fn offset(self, dx: i32, dy: i32) -> Self {
        Self::new(self.x + dx, self.y + dy)
    }
}

/// Kind of an element in the schematic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ElementKind {
    /// Built-in EWB part (`PartNum` 0..39).
    Builtin(u32),
    /// Virtual instrument (`Instrument` block).
    Instrument(u32),
    /// Library component (`ExtComp`), e.g. `ANALOG:555` or `DIGITAL:And2`.
    External { library: String, name: String },
    /// Hierarchical macro icon (`MacroIcon`) placed on the sheet.
    Macro { name: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Component {
    /// Sequential index among all elements (`Comp`, `Instrument`, `ExtComp`).
    pub id: usize,
    pub kind: ElementKind,
    pub ref_id: String,
    pub position: Point,
    /// Rotation / mirror code (0..7).
    pub rotation: u8,
    /// Explicit pin offsets `(pin, dx, dy)` for components placed or rotated
    /// in the editor. Imported components keep `None` and use the catalog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pins: Option<Vec<(u32, i32, i32)>>,
    pub values: Vec<f64>,
    pub model_units: Vec<i64>,
    pub model_name: String,
    pub label: Option<String>,
    pub status: i32,
    /// Extra implementation specific fields (label placement, flags, ...), informational.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra: Vec<(String, String)>,
}

impl Component {
    pub fn part_num(&self) -> Option<u32> {
        match self.kind {
            ElementKind::Builtin(n) => Some(n),
            _ => None,
        }
    }

    /// Internal or external type name, e.g. `RESISTOR`, `ANALOG:555`.
    pub fn type_name(&self) -> String {
        match &self.kind {
            ElementKind::Builtin(n) => catalog::part_name(*n).to_string(),
            ElementKind::Instrument(n) => catalog::instrument_name(*n).to_string(),
            ElementKind::External { library, name } => format!("{library}:{name}"),
            ElementKind::Macro { name } => format!("MACRO:{name}"),
        }
    }

    /// Absolute pin position when pin geometry is known.
    pub fn pin_position(&self, pin: u32) -> Option<Point> {
        if let Some(pins) = &self.pins {
            let (_, dx, dy) = pins.iter().find(|(p, _, _)| *p == pin)?;
            return Some(self.position.offset(*dx, *dy));
        }
        if let Some(partnum) = self.part_num() {
            if let Some(pins) = catalog::pin_offsets(partnum, self.rotation) {
                if let Some(&(_, dx, dy)) = pins.iter().find(|(p, _, _)| *p == pin) {
                    return Some(self.position.offset(dx, dy));
                }
            }
            return None;
        }
        match &self.kind {
            ElementKind::External { library, name } => {
                let pins = crate::edit::external_pin_offsets(library, name, self.rotation)?;
                let &(_, dx, dy) = pins.iter().find(|(p, _, _)| *p == pin)?;
                Some(self.position.offset(dx, dy))
            }
            ElementKind::Instrument(n) => {
                let (dx, dy) = crate::edit::instrument_pin_offsets(*n, pin)?;
                Some(self.position.offset(dx, dy))
            }
            _ => None,
        }
    }

    /// All known pin offsets `(pin, dx, dy)` for this component, including
    /// synthetic geometry of imported DIGITAL cells and virtual instruments.
    pub fn known_pins(&self) -> Option<Vec<(u32, i32, i32)>> {
        if let Some(p) = &self.pins {
            return Some(p.clone());
        }
        if let Some(partnum) = self.part_num() {
            return catalog::pin_offsets(partnum, self.rotation).map(|p| p.to_vec());
        }
        match &self.kind {
            ElementKind::External { library, name } => {
                crate::edit::external_pin_offsets(library, name, self.rotation)
            }
            ElementKind::Instrument(n) if (2..=7).contains(n) => {
                let mut pins = Vec::new();
                for pin in 0..24 {
                    if let Some((dx, dy)) = crate::edit::instrument_pin_offsets(*n, pin) {
                        pins.push((pin, dx, dy));
                    }
                }
                Some(pins)
            }
            _ => None,
        }
    }

    pub fn is_ground(&self) -> bool {
        matches!(self.kind, ElementKind::Builtin(8))
    }

    pub fn is_node_marker(&self) -> bool {
        matches!(self.kind, ElementKind::Builtin(39))
    }

    pub fn is_connector(&self) -> bool {
        matches!(self.kind, ElementKind::Builtin(9))
    }

    /// True when EWB stores the reference id as a legacy top-level `RefID`
    /// line instead of inside `Common` (e.g. the 555VAR potentiometer `R0`).
    pub fn has_legacy_top_ref(&self) -> bool {
        self.extra
            .iter()
            .any(|(k, v)| k == "legacy_top_ref" && v == "1")
    }

    /// Human readable primary value in EWB style, e.g. `3.3 k Ohm`, `0.01 uF`, `5 V`.
    pub fn value_label(&self) -> Option<String> {
        if let ElementKind::External { library, name } = &self.kind {
            if library.eq_ignore_ascii_case("ANALOG") {
                match name.to_ascii_uppercase().as_str() {
                    "POT" => {
                        let key = self.values.first().copied().unwrap_or(0.0).round() as i32;
                        let key = char::from_u32(key as u32)
                            .filter(|c| c.is_ascii_graphic())
                            .unwrap_or('?');
                        let total = self.values.get(1).copied().unwrap_or(0.0);
                        let pos = self.values.get(2).copied().unwrap_or(50.0);
                        let unit = match self.model_units.get(1).copied().unwrap_or(0) {
                            -1 => "Ohm",
                            1 => "M Ohm",
                            _ => "k Ohm",
                        };
                        return Some(format!(
                            "[{key}]/{} {} /{}%",
                            trim_plain(total),
                            unit,
                            trim_plain(pos)
                        ));
                    }
                    "POLY" => {
                        let terms = [
                            (1usize, "V1"),
                            (2, "V2"),
                            (3, "V3"),
                            (4, "V1^2"),
                            (5, "V1V2"),
                            (6, "V1V3"),
                            (7, "V2^2"),
                            (8, "V2V3"),
                            (9, "V3^2"),
                        ];
                        let mut parts = Vec::new();
                        for (idx, term) in terms {
                            let coeff = self.values.get(idx).copied().unwrap_or(0.0);
                            if coeff.abs() > 1e-12 {
                                if (coeff - 1.0).abs() < 1e-9 {
                                    parts.push(term.to_string());
                                } else {
                                    parts.push(format!("{}{}", trim_plain(coeff), term));
                                }
                            }
                        }
                        if parts.is_empty() {
                            return None;
                        }
                        return Some(parts.join("+"));
                    }
                    "MULT" => {
                        let a = self.values.first().copied().unwrap_or(1.0);
                        let b = self.values.get(1).copied().unwrap_or(0.0);
                        return Some(format!(
                            "{} V/V/{} V",
                            trim_plain(a),
                            trim_plain(b)
                        ));
                    }
                    "BEEPER" => {
                        let f = self.values.first().copied().unwrap_or(0.0);
                        return Some(format!("{} Hz", trim_plain(f)));
                    }
                    "POLCAP" => {
                        let v = self.values.first().copied().unwrap_or(0.0);
                        let unit = match self.model_units.first().copied().unwrap_or(0) {
                            -1 => "nF",
                            0 => "uF",
                            1 => "mF",
                            2 => "F",
                            3 => "kF",
                            _ => "uF",
                        };
                        return Some(format!("{} {}", trim_plain(v), unit));
                    }
                    "AM" => {
                        let v0 = self.values.first().copied().unwrap_or(0.0);
                        let v1 = self.values.get(1).copied().unwrap_or(0.0);
                        let v3 = self.values.get(3).copied().unwrap_or(0.0);
                        let u0 = match self.model_units.first().copied().unwrap_or(0) {
                            0 => "V",
                            1 => "mV",
                            2 => "uV",
                            3 => "kV",
                            _ => "V",
                        };
                        let freq_units = ["Hz", "kHz", "MHz", "GHz"];
                        let u1 = freq_units
                            .get(self.model_units.get(1).copied().unwrap_or(0).clamp(0, 3) as usize)
                            .copied()
                            .unwrap_or("Hz");
                        let u3 = freq_units
                            .get(self.model_units.get(3).copied().unwrap_or(0).clamp(0, 3) as usize)
                            .copied()
                            .unwrap_or("Hz");
                        return Some(format!(
                            "{} {}/{} {}/{} {}",
                            trim_plain(v0),
                            u0,
                            trim_plain(v1),
                            u1,
                            trim_plain(v3),
                            u3
                        ));
                    }
                    "BAR" | "DBAR" => {
                        let v = self.values.first().copied().unwrap_or(0.0);
                        return Some(format!("{} V", trim_plain(v)));
                    }
                    "VARL" => {
                        let key = self.values.first().copied().unwrap_or(0.0).round() as i32;
                        let key = char::from_u32(key as u32)
                            .filter(|c| c.is_ascii_graphic())
                            .unwrap_or('?');
                        let value = self.values.get(1).copied().unwrap_or(0.0);
                        let pct = self.values.get(2).copied().unwrap_or(0.0);
                        let unit = match self.model_units.get(1).copied().unwrap_or(0) {
                            -1 => "uH",
                            0 => "mH",
                            1 => "H",
                            2 => "kH",
                            _ => "uH",
                        };
                        return Some(format!(
                            "[{key}]/{} {}/{}%",
                            trim_plain(value),
                            unit,
                            trim_plain(pct)
                        ));
                    }
                    _ => return None,
                }
            }
            return None;
        }
        let v = *self.values.first()?;
        let code = self.model_units.first().copied().unwrap_or(0);
        let fmt = |val: f64, unit: &str| format!("{} {}", trim_plain(val), unit);
        match self.kind {
            ElementKind::Builtin(1) => {
                let u = match code {
                    0 => "Ohm",
                    1 => "k Ohm",
                    2 => "M Ohm",
                    3 => "m Ohm",
                    _ => "Ohm",
                };
                Some(fmt(v, u))
            }
            ElementKind::Builtin(3) => {
                let u = match code {
                    0 => "pF",
                    1 => "nF",
                    2 => "uF",
                    3 => "mF",
                    _ => "F",
                };
                Some(fmt(v, u))
            }
            ElementKind::Builtin(6) => {
                let u = match code {
                    0 => "uH",
                    1 => "mH",
                    2 => "H",
                    3 => "nH",
                    _ => "H",
                };
                Some(fmt(v, u))
            }
            ElementKind::Builtin(2) => {
                let u = match code {
                    0 => "uV",
                    1 => "mV",
                    2 => "V",
                    3 => "kV",
                    _ => "V",
                };
                Some(fmt(v, u))
            }
            ElementKind::Builtin(0) | ElementKind::Builtin(7) => {
                let (amp_units, freq_units): (&[&str], &[&str]) = if matches!(
                    self.kind,
                    ElementKind::Builtin(0)
                ) {
                    (&["uV", "mV", "V", "kV"], &["Hz", "kHz", "MHz", "GHz"])
                } else {
                    (&["uA", "mA", "A", "kA"], &["Hz", "kHz", "MHz", "GHz"])
                };
                let amp_unit = amp_units.get(code.clamp(0, 3) as usize).copied().unwrap_or("V");
                let freq = self.values.get(1).copied().unwrap_or(0.0);
                let freq_code = self.model_units.get(1).copied().unwrap_or(0);
                let freq_unit = freq_units.get(freq_code.clamp(0, 3) as usize).copied().unwrap_or("Hz");
                let phase = self.values.get(2).copied().unwrap_or(0.0);
                Some(format!(
                    "{} {}/{} {}/{} Deg",
                    trim_plain(v),
                    amp_unit,
                    trim_plain(freq),
                    freq_unit,
                    trim_plain(phase)
                ))
            }
            ElementKind::Builtin(10) => {
                let u = match code {
                    0 => "uA",
                    1 => "mA",
                    2 => "A",
                    3 => "kA",
                    _ => "A",
                };
                Some(fmt(v, u))
            }
            ElementKind::Builtin(18) => {
                // EWB stores bulb power first (W), rated voltage second (V).
                let p = self.values.get(1).copied().unwrap_or(0.0);
                Some(format!("{} W/{} V", trim_plain(v), trim_plain(p)))
            }
            ElementKind::Builtin(20) => {
                let a = self.values.get(1).copied().unwrap_or(0.0);
                Some(format!("{} A", trim_plain(a)))
            }
            ElementKind::Builtin(21) => {
                let t = self.values.get(2).copied().unwrap_or(0.0);
                Some(format!("{} s", trim_plain(t)))
            }
            ElementKind::Builtin(35) => {
                let gain = self.values.first().copied().unwrap_or(1.0);
                Some(format!("{} Ohm", trim_plain(gain)))
            }
            ElementKind::Builtin(8) | ElementKind::Builtin(39) | ElementKind::Builtin(9) => None,
            ElementKind::Macro { .. } => None,
            _ => None,
        }
    }

}

fn trim_plain(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 && v.abs() < 1e15 {
        format!("{}", v.round() as i64)
    } else {
        let mut s = format!("{v:.6}");
        while s.contains('.') && s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
        s
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Endpoint {
    /// Element index in [`Schematic::components`].
    pub element: usize,
    pub pin: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Wire {
    pub from: Endpoint,
    pub to: Endpoint,
    /// Detached `from` endpoint position (when set, `from` is ignored and this
    /// wire end is free). Lets a wire be detached without deleting it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_from: Option<Point>,
    /// Detached `to` endpoint position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_to: Option<Point>,
    /// Stored route segments `(direction_code, length)` relative to `from`
    /// (or to `free_from` when the start side is detached).
    pub segments: Option<Vec<(u8, i32)>>,
    pub color: u32,
    /// Arbitrary custom color as `0xRRGGBB` (the 11th, custom palette entry).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_color: Option<u32>,
    pub wire_id: i32,
    pub node: String,
    pub x_factor: f64,
    pub y_factor: f64,
}

impl Wire {
    /// True when at least one end is detached from its pin.
    pub fn is_detached(&self) -> bool {
        self.free_from.is_some() || self.free_to.is_some()
    }
}

/// Direction code helpers. Codes: 1=+x, 2=+y, 4=-x, 8=-y, diagonals 3,6,9,12.
pub fn step(d: u8, n: i32, p: Point) -> Point {
    let dx = if d & 1 != 0 {
        n
    } else if d & 4 != 0 {
        -n
    } else {
        0
    };
    let dy = if d & 2 != 0 {
        n
    } else if d & 8 != 0 {
        -n
    } else {
        0
    };
    Point::new(p.x + dx, p.y + dy)
}

pub fn opposite_dir(d: u8) -> u8 {
    ((d & 0x3) << 2) | ((d & 0xC) >> 2)
}

/// EWB component orientation code (0..7) applied to a pin offset.
/// The eight codes are the dihedral symmetries of the symbol in y-up
/// schematic coordinates (rotations and reflections, as used by EWB 5.12).
pub fn orientation_transform(rotation: u8, dx: i32, dy: i32) -> (i32, i32) {
    match rotation & 7 {
        0 => (dx, dy),
        1 => (-dy, dx),  // 90° CCW
        2 => (-dx, -dy), // 180°
        3 => (dy, dx),   // 90° CCW + mirror X
        4 => (dx, -dy),  // mirror X
        5 => (-dy, -dx), // 270° CCW + mirror X
        6 => (-dx, dy),  // mirror Y
        _ => (dy, -dx),  // 270° CCW (90° CW)
    }
}

/// Simple orthogonal (Manhattan) route between two points: one segment when
/// aligned, otherwise horizontal first and then vertical.
pub fn auto_route(a: Point, b: Point) -> Vec<(u8, i32)> {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let mut segs = Vec::new();
    if dx != 0 {
        segs.push((if dx > 0 { 1u8 } else { 4u8 }, dx.abs()));
    }
    if dy != 0 {
        segs.push((if dy > 0 { 2u8 } else { 8u8 }, dy.abs()));
    }
    segs
}

/// Word Generator configuration recovered from EWB `InstSettings`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WordGenSettings {
    /// Pattern words starting at address 0 (`V` fields in EWB files).
    #[serde(default)]
    pub words: Vec<u16>,
    #[serde(default)]
    pub initial: u16,
    #[serde(default)]
    pub final_word: u16,
}

/// Logic Analyzer configuration recovered from EWB `InstSettings`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LogicAnalyzerSettings {
    #[serde(default)]
    pub clocks_per_div: i32,
    #[serde(default)]
    pub clock_mode: i32,
    #[serde(default)]
    pub values: Vec<i64>,
}

/// Instrument settings stored in the project (not part of the circuit graph).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct InstrumentSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wordgen: Option<WordGenSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logic_analyzer: Option<LogicAnalyzerSettings>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Schematic {
    pub name: String,
    pub description: String,
    pub components: Vec<Component>,
    pub wires: Vec<Wire>,
    /// Pin positions for external components / instruments derived from wire routes.
    #[serde(skip)]
    pub derived_pins: HashMap<(usize, u32), Point>,
    /// Settings of virtual instruments (Word Generator pattern, Logic Analyzer scale, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instrument_settings: Option<InstrumentSettings>,
    /// Unknown JSON fields from a newer/hand-edited `.ecsch` project, kept
    /// verbatim so opening and re-saving a project never drops forward-compatible
    /// data added by future ElectricCraft versions.
    #[serde(flatten, default)]
    pub extra_fields: std::collections::BTreeMap<String, serde_json::Value>,
}

impl Schematic {
    pub fn element(&self, idx: usize) -> Option<&Component> {
        self.components.get(idx)
    }

    /// Absolute pin position, falling back to positions derived from wires.
    pub fn pin_position(&self, element: usize, pin: u32) -> Option<Point> {
        if let Some(c) = self.components.get(element) {
            if let Some(p) = c.pin_position(pin) {
                return Some(p);
            }
        }
        self.derived_pins.get(&(element, pin)).copied()
    }

    /// Walk wire segments anchored at `from` pin of `wire`.
    pub fn wire_points(&self, wire: &Wire) -> Vec<Point> {
        self.wire_points_with(wire, |e, p| self.pin_position(e, p))
    }

    pub fn wire_points_with(
        &self,
        wire: &Wire,
        pin: impl Fn(usize, u32) -> Option<Point>,
    ) -> Vec<Point> {
        let pa = wire.free_from.or_else(|| pin(wire.from.element, wire.from.pin));
        let pb = wire.free_to.or_else(|| pin(wire.to.element, wire.to.pin));
        match &wire.segments {
            Some(segs) if !segs.is_empty() => {
                if let Some(start) = pa {
                    let mut pts = vec![start];
                    let mut cur = start;
                    for &(d, n) in segs {
                        cur = step(d, n, cur);
                        pts.push(cur);
                    }
                    return pts;
                }
                if let Some(end) = pb {
                    let mut rev = vec![end];
                    let mut cur = end;
                    for &(d, n) in segs.iter().rev() {
                        cur = step(opposite_dir(d), n, cur);
                        rev.push(cur);
                    }
                    rev.reverse();
                    return rev;
                }
                let a = self.components.get(wire.from.element).map(|c| c.position);
                let Some(start) = a else { return vec![] };
                let mut pts = vec![start];
                let mut cur = start;
                for &(d, n) in segs {
                    cur = step(d, n, cur);
                    pts.push(cur);
                }
                pts
            }
            _ => {
                if let (Some(a), Some(b)) = (pa, pb) {
                    return vec![a, b];
                }
                // Unknown pins: best effort straight line between element origins.
                match (
                    self.components.get(wire.from.element).map(|c| c.position),
                    self.components.get(wire.to.element).map(|c| c.position),
                ) {
                    (Some(a), Some(b)) if a != b => vec![a, b],
                    _ => vec![],
                }
            }
        }
    }

    /// Recover pin positions of external components/instruments from wire routes.
    pub fn derive_pins(&mut self) {
        for _ in 0..16 {
            let mut changed = false;
            let mut new_pins: Vec<((usize, u32), Point)> = Vec::new();
            for wire in &self.wires {
                let Some(segs) = wire.segments.as_ref().filter(|s| !s.is_empty()) else {
                    continue;
                };
                let pin_of = |el: usize, pin: u32| -> Option<Point> {
                    if let Some(c) = self.components.get(el) {
                        if let Some(p) = c.pin_position(pin) {
                            return Some(p);
                        }
                    }
                    self.derived_pins.get(&(el, pin)).copied()
                };
                let pa = wire
                    .free_from
                    .or_else(|| pin_of(wire.from.element, wire.from.pin));
                let pb = wire
                    .free_to
                    .or_else(|| pin_of(wire.to.element, wire.to.pin));
                match (pa, pb) {
                    (Some(start), None) => {
                        let mut cur = start;
                        for &(d, n) in segs {
                            cur = step(d, n, cur);
                        }
                        new_pins.push(((wire.to.element, wire.to.pin), cur));
                    }
                    (None, Some(end)) => {
                        let mut cur = end;
                        for &(d, n) in segs.iter().rev() {
                            cur = step(opposite_dir(d), n, cur);
                        }
                        new_pins.push(((wire.from.element, wire.from.pin), cur));
                    }
                    _ => {}
                }
            }
            for (key, p) in new_pins {
                if self.derived_pins.get(&key).copied() != Some(p) {
                    self.derived_pins.insert(key, p);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }

    /// Connected nets built with union-find over wire endpoints.
    pub fn nets(&self) -> Vec<Net> {
        let mut ids: HashMap<Endpoint, usize> = HashMap::new();
        let mut parent: Vec<usize> = Vec::new();
        let find = |x: usize, parent: &mut Vec<usize>| -> usize {
            let mut r = x;
            while parent[r] != r {
                r = parent[r];
            }
            let mut c = x;
            while parent[c] != r {
                let next = parent[c];
                parent[c] = r;
                c = next;
            }
            r
        };
        let intern = |ep: Endpoint,
                          ids: &mut HashMap<Endpoint, usize>,
                          parent: &mut Vec<usize>|
         -> usize {
            if let Some(&i) = ids.get(&ep) {
                return i;
            }
            let i = parent.len();
            parent.push(i);
            ids.insert(ep, i);
            i
        };
        for w in &self.wires {
            // A detached wire end connects no pins; dangling wires do not join nets.
            if w.is_detached() {
                continue;
            }
            let a = intern(w.from, &mut ids, &mut parent);
            let b = intern(w.to, &mut ids, &mut parent);
            let ra = find(a, &mut parent);
            let rb = find(b, &mut parent);
            if ra != rb {
                parent[rb] = ra;
            }
        }
        let mut groups: HashMap<usize, Vec<Endpoint>> = HashMap::new();
        for (&ep, &id) in &ids {
            let root = find(id, &mut parent);
            groups.entry(root).or_default().push(ep);
        }
        let mut nets: Vec<Net> = groups
            .into_values()
            .map(|mut pins| {
                pins.sort_by_key(|e| (e.element, e.pin));
                Net { pins }
            })
            .collect();
        nets.sort_by_key(|n| (n.pins[0].element, n.pins[0].pin));
        nets
    }

    /// Bounding box of all components and wires (file coordinates).
    pub fn bounds(&self) -> Option<(Point, Point)> {
        let mut min = Point::new(i32::MAX, i32::MAX);
        let mut max = Point::new(i32::MIN, i32::MIN);
        let mut seen = false;
        let mut grow = |p: Point, seen: &mut bool| {
            *seen = true;
            min.x = min.x.min(p.x);
            min.y = min.y.min(p.y);
            max.x = max.x.max(p.x);
            max.y = max.y.max(p.y);
        };
        for c in &self.components {
            grow(c.position, &mut seen);
            if let ElementKind::Builtin(n) = c.kind {
                let pins: Vec<(u32, i32, i32)> = if let Some(p) = &c.pins {
                    p.clone()
                } else {
                    catalog::pin_offsets(n, c.rotation)
                        .map(|p| p.to_vec())
                        .unwrap_or_default()
                };
                for (_, dx, dy) in pins {
                    grow(c.position.offset(dx, dy), &mut seen);
                }
            }
        }
        for p in self.derived_pins.values() {
            grow(*p, &mut seen);
        }
        for w in &self.wires {
            for p in self.wire_points(w) {
                grow(p, &mut seen);
            }
        }
        if seen {
            Some((min, max))
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Net {
    pub pins: Vec<Endpoint>,
}
