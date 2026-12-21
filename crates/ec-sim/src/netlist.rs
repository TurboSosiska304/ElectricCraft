//! Convert a schematic model into a circuit netlist with node numbers.

use crate::SimOptions;
use ec_core::{catalog, ElementKind, Schematic};
use std::collections::HashMap;

pub const VT: f64 = 0.025_851_999_786;

/// Waveform of an independent source.
#[derive(Debug, Clone, Copy)]
pub enum Waveform {
    Dc(f64),
    Sin {
        amp: f64,
        freq: f64,
        phase_deg: f64,
        offset: f64,
    },
    Square {
        amp: f64,
        freq: f64,
        phase_deg: f64,
        offset: f64,
    },
    Triangle {
        amp: f64,
        freq: f64,
        phase_deg: f64,
        offset: f64,
    },
}

impl Waveform {
    /// Build a periodic waveform from a Function Generator selector code:
    /// `0` sine, `1` square, `2` triangle.
    pub fn periodic(code: i64, amp: f64, freq: f64, offset: f64, phase_deg: f64) -> Self {
        match code {
            1 => Waveform::Square {
                amp,
                freq,
                phase_deg,
                offset,
            },
            2 => Waveform::Triangle {
                amp,
                freq,
                phase_deg,
                offset,
            },
            _ => Waveform::Sin {
                amp,
                freq,
                phase_deg,
                offset,
            },
        }
    }

    fn periodic_parts(&self) -> Option<(f64, f64, f64, f64)> {
        match *self {
            Waveform::Dc(_) => None,
            Waveform::Sin {
                amp,
                freq,
                phase_deg,
                offset,
            }
            | Waveform::Square {
                amp,
                freq,
                phase_deg,
                offset,
            }
            | Waveform::Triangle {
                amp,
                freq,
                phase_deg,
                offset,
            } => Some((amp, freq, phase_deg, offset)),
        }
    }

    /// Value used for the DC operating point (periodic sources use their DC offset).
    pub fn dc(&self) -> f64 {
        match self {
            Waveform::Dc(v) => *v,
            _ => self.periodic_parts().map(|(_, _, _, o)| o).unwrap_or(0.0),
        }
    }
    pub fn at(&self, t: f64) -> f64 {
        match self {
            Waveform::Dc(v) => *v,
            _ => {
                let Some((amp, freq, phase_deg, offset)) = self.periodic_parts() else {
                    return 0.0;
                };
                let phase = std::f64::consts::TAU * freq * t + phase_deg.to_radians();
                let shape = match self {
                    Waveform::Sin { .. } => phase.sin(),
                    Waveform::Square { .. } => {
                        if phase.sin() >= 0.0 {
                            1.0
                        } else {
                            -1.0
                        }
                    }
                    Waveform::Triangle { .. } => {
                        (2.0 / std::f64::consts::PI) * phase.sin().asin()
                    }
                    Waveform::Dc(_) => 0.0,
                };
                offset + amp * shape
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct DiodeModel {
    pub is: f64,
    pub n: f64,
    pub zener: Option<f64>,
    pub zener_is: f64,
}

#[derive(Debug, Clone)]
pub enum Kind {
    Resistor { r: f64 },
    Capacitor { c: f64 },
    Inductor { l: f64 },
    VSource { v: Waveform },
    ISource { i: Waveform },
    Diode(DiodeModel),
    Bjt { pnp: bool },
    Opamp { gain: f64 },
    Voltmeter,
    Ammeter,
}

#[derive(Debug, Clone)]
pub struct Element {
    pub comp_id: usize,
    pub ref_id: String,
    pub kind: Kind,
    /// Node numbers. 2-terminal: [a, b]; BJT: [base, collector, emitter];
    /// opamp: [non-inverting, inverting, output].
    pub nodes: Vec<usize>,
    /// MNA branch unknown index (voltage sources, inductors, ammeters, opamps).
    pub branch: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct SwitchInfo {
    pub comp_id: usize,
    pub ref_id: String,
    pub pins: Vec<u32>,
    pub closed: bool,
}

#[derive(Debug, Clone)]
pub struct Circuit {
    /// Node count including ground node 0.
    pub nodes: usize,
    pub node_names: Vec<String>,
    pub elements: Vec<Element>,
    pub branches: usize,
    pub warnings: Vec<String>,
    pub pin_node: HashMap<(usize, u32), usize>,
    pub switches: Vec<SwitchInfo>,
}

struct Dsu {
    parent: Vec<usize>,
}

impl Dsu {
    fn new() -> Self {
        Self { parent: Vec::new() }
    }
    fn add(&mut self) -> usize {
        let i = self.parent.len();
        self.parent.push(i);
        i
    }
    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }
    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            self.parent[rb] = ra;
        }
    }
}

fn scaled_value(c: &ec_core::Component) -> f64 {
    c.values.first().copied().unwrap_or(0.0)
}

fn unit_code(c: &ec_core::Component) -> i64 {
    c.model_units.first().copied().unwrap_or(0)
}

pub fn resistor_scale(code: i64) -> f64 {
    match code {
        0 => 1.0,
        1 => 1e3,
        2 => 1e6,
        3 => 1e-3,
        _ => 1.0,
    }
}

pub fn capacitor_scale(code: i64) -> f64 {
    match code {
        0 => 1e-12,
        1 => 1e-9,
        2 => 1e-6,
        3 => 1e-3,
        _ => 1.0,
    }
}

pub fn inductor_scale(code: i64) -> f64 {
    match code {
        0 => 1e-6,
        1 => 1e-3,
        2 => 1.0,
        3 => 1e-9,
        _ => 1.0,
    }
}

pub fn voltage_scale(code: i64) -> f64 {
    match code {
        0 => 1e-6,
        1 => 1e-3,
        2 => 1.0,
        3 => 1e3,
        _ => 1.0,
    }
}

pub fn current_scale(code: i64) -> f64 {
    match code {
        0 => 1e-6,
        1 => 1e-3,
        2 => 1.0,
        3 => 1e3,
        _ => 1.0,
    }
}

pub fn frequency_scale(code: i64) -> f64 {
    match code {
        0 => 1.0,
        1 => 1e3,
        2 => 1e6,
        3 => 1e9,
        _ => 1.0,
    }
}

pub fn build_circuit(sch: &Schematic, opts: &SimOptions) -> Circuit {
    let mut warnings: Vec<String> = Vec::new();
    let mut dsu = Dsu::new();
    let mut key_idx: HashMap<(usize, u32), usize> = HashMap::new();
    let mut key_order: Vec<(usize, u32)> = Vec::new();

    let key = |dsu: &mut Dsu,
                   key_idx: &mut HashMap<(usize, u32), usize>,
                   key_order: &mut Vec<(usize, u32)>,
                   el: usize,
                   pin: u32|
     -> usize {
        if let Some(&i) = key_idx.get(&(el, pin)) {
            return i;
        }
        let i = dsu.add();
        key_idx.insert((el, pin), i);
        key_order.push((el, pin));
        i
    };

    // Ensure pins known from geometry exist.
    for c in &sch.components {
        for (pin, _) in sch.component_pins(c.id) {
            key(&mut dsu, &mut key_idx, &mut key_order, c.id, pin);
        }
    }
    // Wires join pins (detached wires are electrically open).
    for w in &sch.wires {
        if w.is_detached() {
            continue;
        }
        let a = key(&mut dsu, &mut key_idx, &mut key_order, w.from.element, w.from.pin);
        let b = key(&mut dsu, &mut key_idx, &mut key_order, w.to.element, w.to.pin);
        dsu.union(a, b);
    }
    // Connectors tie all their pins together.
    for c in &sch.components {
        if matches!(c.kind, ElementKind::Builtin(9)) {
            let mut pins = vec![0u32, 1, 2, 3];
            for (pin, _) in sch.component_pins(c.id) {
                if !pins.contains(&pin) {
                    pins.push(pin);
                }
            }
            let first = key(&mut dsu, &mut key_idx, &mut key_order, c.id, pins[0]);
            for &pin in &pins[1..] {
                let k = key(&mut dsu, &mut key_idx, &mut key_order, c.id, pin);
                dsu.union(first, k);
            }
        }
    }
    // Ground symbol ties to special ground key.
    let ground_key = key(
        &mut dsu,
        &mut key_idx,
        &mut key_order,
        usize::MAX,
        0,
    );
    for c in &sch.components {
        if matches!(c.kind, ElementKind::Builtin(8)) {
            let k = key(&mut dsu, &mut key_idx, &mut key_order, c.id, 0);
            dsu.union(ground_key, k);
        }
    }

    // Switches change connectivity.
    let mut switches: Vec<SwitchInfo> = Vec::new();
    for c in &sch.components {
        if !matches!(c.kind, ElementKind::Builtin(38)) {
            continue;
        }
        let closed = opts.closed_switches.contains(&c.id);
        let mut pins: Vec<u32> = sch.component_pins(c.id).into_iter().map(|(p, _)| p).collect();
        if pins.is_empty() {
            pins = vec![0, 1];
        }
        pins.sort_unstable();
        pins.dedup();
        for &p in &pins {
            key(&mut dsu, &mut key_idx, &mut key_order, c.id, p);
        }
        if closed {
            if pins.len() >= 2 {
                let a = key(&mut dsu, &mut key_idx, &mut key_order, c.id, pins[0]);
                let b = key(&mut dsu, &mut key_idx, &mut key_order, c.id, pins[1]);
                dsu.union(a, b);
            }
        } else if pins.len() >= 3 {
            // SPDT-style switch: the opposite throw is connected when open.
            let a = key(&mut dsu, &mut key_idx, &mut key_order, c.id, pins[0]);
            let b = key(&mut dsu, &mut key_idx, &mut key_order, c.id, pins[2]);
            dsu.union(a, b);
        }
        switches.push(SwitchInfo {
            comp_id: c.id,
            ref_id: c.ref_id.clone(),
            pins,
            closed,
        });
    }

    // Assign node numbers: ground root is node 0.
    let ground_root = dsu.find(ground_key);
    let mut root_to_node: HashMap<usize, usize> = HashMap::new();
    root_to_node.insert(ground_root, 0);
    let mut node_names: Vec<String> = vec!["0 (GND)".to_string()];
    let mut pin_node: HashMap<(usize, u32), usize> = HashMap::new();
    for &(el, pin) in &key_order {
        let root = dsu.find(key_idx[&(el, pin)]);
        let node = if root == ground_root {
            0
        } else if let Some(&n) = root_to_node.get(&root) {
            n
        } else {
            let n = node_names.len();
            root_to_node.insert(root, n);
            node_names.push(format!("N{n}"));
            n
        };
        pin_node.insert((el, pin), node);
    }

    let node_of = |pin_node: &HashMap<(usize, u32), usize>, el: usize, pin: u32| -> Option<usize> {
        pin_node.get(&(el, pin)).copied()
    };

    let mut elements: Vec<Element> = Vec::new();
    let warn_once = |warnings: &mut Vec<String>, msg: String| {
        if !warnings.contains(&msg) {
            warnings.push(msg);
        }
    };

    for c in &sch.components {
        let label = if c.ref_id.is_empty() {
            format!("#{}", c.id)
        } else {
            c.ref_id.clone()
        };
        let mut push2 = |kind: Kind, p0: u32, p1: u32| {
            let a = node_of(&pin_node, c.id, p0);
            let b = node_of(&pin_node, c.id, p1);
            if let (Some(a), Some(b)) = (a, b) {
                elements.push(Element {
                    comp_id: c.id,
                    ref_id: label.clone(),
                    kind,
                    nodes: vec![a, b],
                    branch: None,
                });
            } else {
                warn_once(
                    &mut warnings,
                    format!("{label}: missing pin connection for {}", c.type_name()),
                );
            }
        };
        match &c.kind {
            ElementKind::Builtin(pn) => match *pn {
                1 => {
                    let r = scaled_value(c) * resistor_scale(unit_code(c));
                    if r <= 0.0 || !r.is_finite() {
                        warn_once(&mut warnings, format!("{label}: invalid resistance, skipped"));
                    } else {
                        push2(Kind::Resistor { r }, 0, 1);
                    }
                }
                3 => {
                    let cap = scaled_value(c) * capacitor_scale(unit_code(c));
                    if cap < 0.0 || !cap.is_finite() {
                        warn_once(&mut warnings, format!("{label}: invalid capacitance, skipped"));
                    } else {
                        push2(Kind::Capacitor { c: cap }, 0, 1);
                    }
                }
                6 => {
                    let l = scaled_value(c) * inductor_scale(unit_code(c));
                    if l <= 0.0 || !l.is_finite() {
                        warn_once(&mut warnings, format!("{label}: invalid inductance, skipped"));
                    } else {
                        push2(Kind::Inductor { l }, 0, 1);
                    }
                }
                2 => {
                    let v = scaled_value(c) * voltage_scale(unit_code(c));
                    push2(Kind::VSource { v: Waveform::Dc(v) }, 0, 1);
                }
                0 => {
                    let amp = scaled_value(c) * voltage_scale(unit_code(c));
                    let fcode = c.model_units.get(1).copied().unwrap_or(0);
                    let freq = c.values.get(1).copied().unwrap_or(0.0) * frequency_scale(fcode);
                    let phase = c.values.get(2).copied().unwrap_or(0.0);
                    push2(
                        Kind::VSource {
                            v: Waveform::Sin {
                                amp,
                                freq,
                                phase_deg: phase,
                                offset: 0.0,
                            },
                        },
                        0,
                        1,
                    );
                }
                10 => {
                    let i = scaled_value(c) * current_scale(unit_code(c));
                    push2(Kind::ISource { i: Waveform::Dc(i) }, 0, 1);
                }
                7 => {
                    let amp = scaled_value(c) * current_scale(unit_code(c));
                    let fcode = c.model_units.get(1).copied().unwrap_or(0);
                    let freq = c.values.get(1).copied().unwrap_or(0.0) * frequency_scale(fcode);
                    let phase = c.values.get(2).copied().unwrap_or(0.0);
                    push2(
                        Kind::ISource {
                            i: Waveform::Sin {
                                amp,
                                freq,
                                phase_deg: phase,
                                offset: 0.0,
                            },
                        },
                        0,
                        1,
                    );
                }
                4 => push2(
                    Kind::Diode(DiodeModel {
                        is: 1e-12,
                        n: 1.0,
                        zener: None,
                        zener_is: 0.0,
                    }),
                    0,
                    1,
                ),
                17 => push2(
                    Kind::Diode(DiodeModel {
                        is: 1e-18,
                        n: 1.8,
                        zener: None,
                        zener_is: 0.0,
                    }),
                    0,
                    1,
                ),
                16 => push2(
                    Kind::Diode(DiodeModel {
                        is: 1e-12,
                        n: 1.0,
                        zener: Some(5.1),
                        zener_is: 1e-3,
                    }),
                    0,
                    1,
                ),
                5 | 11 => {
                    // EWB pins (y-up geometry): 0 = base, 1 = collector, 2 = emitter
                    let b = node_of(&pin_node, c.id, 0);
                    let col = node_of(&pin_node, c.id, 1);
                    let e = node_of(&pin_node, c.id, 2);
                    match (b, col, e) {
                        (Some(b), Some(col), Some(e)) => elements.push(Element {
                            comp_id: c.id,
                            ref_id: label.clone(),
                            kind: Kind::Bjt { pnp: *pn == 11 },
                            nodes: vec![b, col, e],
                            branch: None,
                        }),
                        _ => warn_once(
                            &mut warnings,
                            format!("{label}: transistor pins not connected"),
                        ),
                    }
                }
                15 => {
                    // EWB pin 0 = inverting (-), pin 1 = non-inverting (+).
                    let m = node_of(&pin_node, c.id, 0);
                    let p = node_of(&pin_node, c.id, 1);
                    let out = node_of(&pin_node, c.id, 2);
                    match (p, m, out) {
                        (Some(p), Some(m), Some(out)) => elements.push(Element {
                            comp_id: c.id,
                            ref_id: label.clone(),
                            kind: Kind::Opamp { gain: 1e5 },
                            nodes: vec![p, m, out],
                            branch: None,
                        }),
                        _ => warn_once(
                            &mut warnings,
                            format!("{label}: op-amp pins not connected"),
                        ),
                    }
                }
                12 => push2(Kind::Ammeter, 0, 1),
                13 => push2(Kind::Voltmeter, 0, 1),
                18 => {
                    // EWB bulb values: [power W, rated voltage V].
                    let p = c.values.first().copied().unwrap_or(10.0);
                    let v = c.values.get(1).copied().unwrap_or(25.0);
                    let r = if p > 0.0 { (v * v) / p } else { 4.0 };
                    push2(Kind::Resistor { r: r.max(1e-3) }, 0, 1);
                }
                19 => push2(Kind::Resistor { r: 1e-3 }, 0, 1),
                8 | 9 | 38 | 39 => {}
                other => {
                    let info = catalog::part_info(other);
                    let desc = info
                        .map(|p| p.description)
                        .unwrap_or("unknown component");
                    warn_once(
                        &mut warnings,
                        format!("{label}: {desc} is not supported by the analog simulator"),
                    );
                }
            },
            ElementKind::External { library, name } => {
                warn_once(
                    &mut warnings,
                    format!("{label}: library block {library}:{name} is not supported in analog mode"),
                );
            }
            ElementKind::Instrument(pn) => match *pn {
                2 => {
                    // Function Generator: + (pin 2) and - (pin 0) relative to COM (pin 1).
                    let values = &c.values;
                    let code = values.first().copied().unwrap_or(0.0).round() as i64;
                    let amp = values.get(1).copied().unwrap_or(1.0);
                    let freq = values.get(2).copied().unwrap_or(1000.0);
                    let offset = values.get(3).copied().unwrap_or(0.0);
                    let conn = |pin: u32| {
                        sch.wires.iter().any(|w| {
                            !w.is_detached()
                                && ((w.from.element == c.id && w.from.pin == pin)
                                    || (w.to.element == c.id && w.to.pin == pin))
                        })
                    };
                    let com = node_of(&pin_node, c.id, 1);
                    let plus = node_of(&pin_node, c.id, 2);
                    let minus = node_of(&pin_node, c.id, 0);
                    if conn(1) && conn(2) {
                        if let (Some(p), Some(m)) = (plus, com) {
                            elements.push(Element {
                                comp_id: c.id,
                                ref_id: format!("{label}+"),
                                kind: Kind::VSource {
                                    v: Waveform::periodic(code, amp, freq, offset, 0.0),
                                },
                                nodes: vec![p, m],
                                branch: None,
                            });
                        }
                    } else {
                        warn_once(
                            &mut warnings,
                            format!("{label}: Function Generator COM/+ pins are not connected"),
                        );
                    }
                    if conn(1) && conn(0) {
                        if let (Some(mn), Some(m)) = (minus, com) {
                            elements.push(Element {
                                comp_id: c.id,
                                ref_id: format!("{label}-"),
                                kind: Kind::VSource {
                                    v: Waveform::periodic(code, -amp, freq, -offset, 0.0),
                                },
                                nodes: vec![mn, m],
                                branch: None,
                            });
                        }
                    }
                }
                3 => {
                    // MultiMeter: mode is stored in values[0] (0 = V, 1 = A, 2 = Ohm).
                    // Current mode inserts an ammeter branch; voltage/resistance modes
                    // only observe the pin nodes and do not load the circuit.
                    let mode = c.values.first().copied().unwrap_or(0.0).round() as i64;
                    if mode == 1 {
                        push2(Kind::Ammeter, 0, 1);
                    }
                }
                4 | 5 => {
                    // Oscilloscope / Bode Plotter probes only observe node voltages;
                    // their pins are already present in pin_node.
                }
                _ => {
                    let name = catalog::instrument_name(*pn);
                    warn_once(
                        &mut warnings,
                        format!("{name}: instrument is not supported by the analog simulator"),
                    );
                }
            },
            ElementKind::Macro { .. } => {}
        }
    }

    // Assign branches for voltage sources, inductors, ammeters and opamps.
    let mut branches = 0usize;
    for e in &mut elements {
        match e.kind {
            Kind::VSource { .. } | Kind::Inductor { .. } | Kind::Ammeter | Kind::Opamp { .. } => {
                e.branch = Some(branches);
                branches += 1;
            }
            _ => {}
        }
    }

    Circuit {
        nodes: node_names.len(),
        node_names,
        elements,
        branches,
        warnings,
        pin_node,
        switches,
    }
}
