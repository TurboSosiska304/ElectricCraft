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
            ElementKind::External { library, name } if library.eq_ignore_ascii_case("DIGITAL") => {
                let pins = crate::edit::digital_pin_offsets(name)?;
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
            ElementKind::External { library, name } if library.eq_ignore_ascii_case("DIGITAL") => {
                crate::edit::digital_pin_offsets(name)
            }
            ElementKind::Instrument(n) if matches!(n, 6 | 7) => {
                let mut pins = Vec::new();
                for pin in 0..16u32 {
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

    /// Human readable primary value, e.g. `3.3 kΩ`, `0.01 µF`, `5 V`.
    pub fn value_label(&self) -> Option<String> {
        let v = *self.values.first()?;
        let code = self.model_units.first().copied().unwrap_or(0);
        let (num, unit) = match self.kind {
            ElementKind::Builtin(1) => {
                // Resistor: model units 0 = Ω, 1 = kΩ, 2 = MΩ
                let u = match code {
                    0 => "Ω",
                    1 => "kΩ",
                    2 => "MΩ",
                    3 => "mΩ",
                    _ => "Ω",
                };
                (v, u.to_string())
            }
            ElementKind::Builtin(3) => {
                // Capacitor: 0 = pF, 1 = nF, 2 = µF, 3 = mF
                let u = match code {
                    0 => "pF",
                    1 => "nF",
                    2 => "µF",
                    3 => "mF",
                    _ => "F",
                };
                (v, u.to_string())
            }
            ElementKind::Builtin(6) => {
                // Inductor: 0 = µH, 1 = mH, 2 = H, 3 = nH
                let u = match code {
                    0 => "µH",
                    1 => "mH",
                    2 => "H",
                    3 => "nH",
                    _ => "H",
                };
                (v, u.to_string())
            }
            ElementKind::Builtin(2) => {
                let u = match code {
                    0 => "µV",
                    1 => "mV",
                    2 => "V",
                    3 => "kV",
                    _ => "V",
                };
                (v, u.to_string())
            }
            ElementKind::Builtin(0) => {
                // AC voltage source: [amplitude, frequency, offset, ...]
                let amp_unit = match code {
                    0 => "µV",
                    1 => "mV",
                    2 => "V",
                    3 => "kV",
                    _ => "V",
                };
                let freq = self.values.get(1).copied().unwrap_or(0.0);
                let freq_code = self.model_units.get(1).copied().unwrap_or(0);
                let freq_unit = match freq_code {
                    0 => "Hz",
                    1 => "kHz",
                    2 => "MHz",
                    3 => "GHz",
                    _ => "Hz",
                };
                return Some(format!(
                    "{} {}Hz",
                    trim_num(v, amp_unit),
                    trim_num(freq, freq_unit)
                ));
            }
            ElementKind::Builtin(7) | ElementKind::Builtin(10) => {
                let u = match code {
                    0 => "A",
                    1 => "mA",
                    2 => "µA",
                    _ => "A",
                };
                (v, u.to_string())
            }
            ElementKind::Builtin(18) => return Some(format!("{} W", trim_plain(v))),
            ElementKind::Builtin(8) | ElementKind::Builtin(39) | ElementKind::Builtin(9) => {
                return None
            }
            _ => return None,
        };
        Some(trim_num(num, &unit))
    }

    /// Value text for labels where the unit is already part of the string.
    fn _unused(&self) {}
}

/// Format a number with minimal digits, appending a unit that already contains
/// its own prefix (so `3.3` + `kΩ` -> `3.3 kΩ`).
fn trim_num(v: f64, unit: &str) -> String {
    format!("{} {}", trim_plain(v), unit)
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
    /// Stored route segments `(direction_code, length)` relative to `from`.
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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Schematic {
    pub name: String,
    pub description: String,
    pub components: Vec<Component>,
    pub wires: Vec<Wire>,
    /// Pin positions for external components / instruments derived from wire routes.
    #[serde(skip)]
    pub derived_pins: HashMap<(usize, u32), Point>,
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
        let pa = pin(wire.from.element, wire.from.pin);
        let pb = pin(wire.to.element, wire.to.pin);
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
        for _ in 0..8 {
            let mut changed = false;
            let mut new_pins: Vec<((usize, u32), Point)> = Vec::new();
            for wire in &self.wires {
                let Some(segs) = wire.segments.as_ref().filter(|s| !s.is_empty()) else {
                    continue;
                };
                let pa = self.pin_position(wire.from.element, wire.from.pin);
                let pb = self.pin_position(wire.to.element, wire.to.pin);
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
                if self.derived_pins.insert(key, p).is_none() {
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
