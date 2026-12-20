//! Combinational digital logic simulation (iterative logic evaluation).

use crate::netlist::{build_circuit, Circuit};
use crate::SimOptions;
use ec_core::{ElementKind, Schematic};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalKind {
    Input,
    Probe,
}

#[derive(Debug, Clone)]
pub struct DigitalSignal {
    pub element: usize,
    pub pin: u32,
    pub label: String,
    pub kind: SignalKind,
    pub value: bool,
    /// Net node number (for debugging / schematic annotation).
    pub node: usize,
}

#[derive(Debug, Clone)]
pub struct DigitalResult {
    pub inputs: Vec<DigitalSignal>,
    pub probes: Vec<DigitalSignal>,
    /// State of digital nets indexed by node (None = analog / unused net).
    pub net_states: Vec<Option<bool>>,
    pub warnings: Vec<String>,
    pub iterations: usize,
    pub settled: bool,
}

/// A digital input pin of a Word Generator (shown as a toggle in the UI).
#[derive(Debug, Clone)]
pub struct DigitalInputPin {
    pub element: usize,
    pub pin: u32,
    pub label: String,
    pub node: usize,
}

#[derive(Debug, Clone)]
enum GateKind {
    Not,
    Buf,
    And(usize),
    Nand(usize),
    Or(usize),
    Nor(usize),
    Xor(usize),
    Xnor(usize),
    HalfAdder,
    FullAdder,
}

#[derive(Debug, Clone)]
struct Gate {
    ref_id: String,
    kind: GateKind,
    inputs: Vec<Option<usize>>,
    /// Output nets indexed by output pin order (0 = main output; adders have 2).
    outputs: Vec<Option<usize>>,
}

impl GateKind {
    fn eval(&self, ins: &[bool]) -> Vec<bool> {
        match self {
            GateKind::Not => vec![!ins.first().copied().unwrap_or(false)],
            GateKind::Buf => vec![ins.first().copied().unwrap_or(false)],
            GateKind::And(_) => vec![ins.iter().all(|&b| b)],
            GateKind::Nand(_) => vec![!ins.iter().all(|&b| b)],
            GateKind::Or(_) => vec![ins.iter().any(|&b| b)],
            GateKind::Nor(_) => vec![!ins.iter().any(|&b| b)],
            GateKind::Xor(_) => vec![ins.iter().filter(|&&b| b).count() % 2 == 1],
            GateKind::Xnor(_) => vec![ins.iter().filter(|&&b| b).count() % 2 == 0],
            GateKind::HalfAdder => {
                let a = ins.first().copied().unwrap_or(false);
                let b = ins.get(1).copied().unwrap_or(false);
                vec![a ^ b, a & b]
            }
            GateKind::FullAdder => {
                let a = ins.first().copied().unwrap_or(false);
                let b = ins.get(1).copied().unwrap_or(false);
                let c = ins.get(2).copied().unwrap_or(false);
                vec![a ^ b ^ c, (a & b) | (c & (a ^ b))]
            }
        }
    }
    fn input_count(&self) -> usize {
        match self {
            GateKind::Not | GateKind::Buf => 1,
            GateKind::And(n)
            | GateKind::Nand(n)
            | GateKind::Or(n)
            | GateKind::Nor(n)
            | GateKind::Xor(n)
            | GateKind::Xnor(n) => *n,
            GateKind::HalfAdder => 2,
            GateKind::FullAdder => 3,
        }
    }
    fn output_count(&self) -> usize {
        match self {
            GateKind::HalfAdder | GateKind::FullAdder => 2,
            _ => 1,
        }
    }
}

fn classify_gate(name: &str) -> Option<GateKind> {
    let up = name.to_ascii_uppercase();
    match up.as_str() {
        "NOT" | "INV" | "INVERTER" => return Some(GateKind::Not),
        "BUF" | "BUFFER" => return Some(GateKind::Buf),
        "XOR" | "XOR2" => return Some(GateKind::Xor(2)),
        "XNOR" | "XNOR2" => return Some(GateKind::Xnor(2)),
        "HA" | "HALFADDER" => return Some(GateKind::HalfAdder),
        "FA" | "FULLADDER" => return Some(GateKind::FullAdder),
        _ => {}
    }
    for (prefix, kind) in [
        ("NAND", 1u8),
        ("AND", 2),
        ("NOR", 3),
        ("OR", 4),
        ("XOR", 5),
        ("XNOR", 6),
    ] {
        if let Some(rest) = up.strip_prefix(prefix) {
            if rest.is_empty() {
                // Dynamic gate with the default two inputs (`AND`, `OR`, ...).
                return Some(match kind {
                    1 => GateKind::Nand(2),
                    2 => GateKind::And(2),
                    3 => GateKind::Nor(2),
                    4 => GateKind::Or(2),
                    5 => GateKind::Xor(2),
                    _ => GateKind::Xnor(2),
                });
            }
            if rest.chars().all(|c| c.is_ascii_digit()) {
                let n: usize = rest.parse().unwrap_or(2).clamp(2, 16);
                return Some(match kind {
                    1 => GateKind::Nand(n),
                    2 => GateKind::And(n),
                    3 => GateKind::Nor(n),
                    4 => GateKind::Or(n),
                    5 => GateKind::Xor(n),
                    _ => GateKind::Xnor(n),
                });
            }
        }
    }
    None
}

/// List Word Generator input pins present on the schematic.
pub fn digital_input_pins(sch: &Schematic) -> Vec<DigitalInputPin> {
    let circuit = build_circuit(sch, &SimOptions::default());
    // Only pins actually attached to a wire act as Word Generator inputs;
    // component geometry now knows every physical pin (0..15 plus trigger 16).
    let mut wired: std::collections::HashSet<(usize, u32)> = std::collections::HashSet::new();
    for w in &sch.wires {
        if w.is_detached() {
            continue;
        }
        wired.insert((w.from.element, w.from.pin));
        wired.insert((w.to.element, w.to.pin));
    }
    let mut out = Vec::new();
    for c in &sch.components {
        if let ElementKind::Instrument(6) = c.kind {
            let base = if c.ref_id.is_empty() {
                format!("WordGen#{}", c.id)
            } else {
                format!("WordGen {}", c.ref_id)
            };
            let mut pins: Vec<u32> = sch
                .component_pins(c.id)
                .into_iter()
                .map(|(p, _)| p)
                .filter(|p| wired.contains(&(c.id, *p)))
                .collect();
            if pins.is_empty() {
                continue;
            }
            pins.sort_unstable();
            pins.dedup();
            for pin in pins {
                if let Some(&node) = circuit.pin_node.get(&(c.id, pin)) {
                    out.push(DigitalInputPin {
                        element: c.id,
                        pin,
                        label: format!("{base} · pin {pin}"),
                        node,
                    });
                }
            }
        }
    }
    out
}

fn pins_of_element(circuit: &Circuit, el: usize) -> Vec<u32> {
    let mut pins: Vec<u32> = circuit
        .pin_node
        .keys()
        .filter(|(e, _)| *e == el)
        .map(|(_, p)| *p)
        .collect();
    pins.sort_unstable();
    pins.dedup();
    pins
}

/// Run digital simulation. Combinational gates are evaluated until stable.
pub fn simulate_digital(sch: &Schematic, opts: &SimOptions) -> Result<DigitalResult, DigitalSignalError> {
    let circuit = build_circuit(sch, opts);
    let mut warnings: Vec<String> = Vec::new();
    let n_nodes = circuit.nodes;
    let mut touched = vec![false; n_nodes];
    let mut drivers: Vec<Option<bool>> = vec![None; n_nodes];
    let mut inputs: Vec<DigitalSignal> = Vec::new();
    let mut probes: Vec<DigitalSignal> = Vec::new();

    // Word Generator pins are inputs driven from options (default low).
    // Only pins that are actually wired act as external digital inputs.
    let mut wired_pins: std::collections::HashSet<(usize, u32)> = std::collections::HashSet::new();
    for w in &sch.wires {
        if w.is_detached() {
            continue;
        }
        wired_pins.insert((w.from.element, w.from.pin));
        wired_pins.insert((w.to.element, w.to.pin));
    }
    for c in &sch.components {
        if let ElementKind::Instrument(6) = c.kind {
            let mut pins = pins_of_element(&circuit, c.id);
            if pins.is_empty() {
                pins = (0..8).collect();
            }
            pins.retain(|p| wired_pins.contains(&(c.id, *p)));
            let base = if c.ref_id.is_empty() {
                format!("WordGen#{}", c.id)
            } else {
                format!("WordGen {}", c.ref_id)
            };
            for pin in pins {
                let Some(&node) = circuit.pin_node.get(&(c.id, pin)) else {
                    continue;
                };
                if node == 0 {
                    continue;
                }
                let val = opts
                    .digital_inputs
                    .get(&(c.id, pin))
                    .copied()
                    .unwrap_or(false);
                touched[node] = true;
                if let Some(prev) = drivers[node] {
                    if prev != val {
                        warnings.push(format!(
                            "{base} pin {pin}: multiple digital drivers on one net"
                        ));
                    }
                }
                drivers[node] = Some(val);
                inputs.push(DigitalSignal {
                    element: c.id,
                    pin,
                    label: format!("{base} · pin {pin}"),
                    kind: SignalKind::Input,
                    value: val,
                    node,
                });
            }
        }
    }

    // Build gates and probes from ExtComp and Logic Analyzer instruments.
    let mut gates: Vec<Gate> = Vec::new();
    let mut unsupported: Vec<String> = Vec::new();
    for c in &sch.components {
        match &c.kind {
            ElementKind::External { library, name } if library.eq_ignore_ascii_case("DIGITAL") => {
                let up = name.to_ascii_uppercase();
                if up == "VOLT" {
                    // DIGITAL:Volt is EWB's +Vcc power terminal: a constant
                    // logic-high source, not a probe.
                    if let Some(&node) = circuit.pin_node.get(&(c.id, 0)) {
                        if node != 0 {
                            touched[node] = true;
                            drivers[node] = Some(true);
                        }
                        inputs.push(DigitalSignal {
                            element: c.id,
                            pin: 0,
                            label: if c.ref_id.is_empty() {
                                format!("Volt#{}", c.id)
                            } else {
                                c.ref_id.clone()
                            },
                            kind: SignalKind::Input,
                            value: true,
                            node,
                        });
                    }
                    continue;
                }
                if matches!(up.as_str(), "PROBER" | "PROBEB" | "PROBE" | "LOGICPROBE") {
                    let node = circuit.pin_node.get(&(c.id, 0)).copied();
                    if let Some(node) = node {
                        if node != 0 {
                            touched[node] = true;
                        }
                        probes.push(DigitalSignal {
                            element: c.id,
                            pin: 0,
                            label: if c.ref_id.is_empty() {
                                format!("{}#{}", name, c.id)
                            } else {
                                c.ref_id.clone()
                            },
                            kind: SignalKind::Probe,
                            value: false,
                            node,
                        });
                    }
                    continue;
                }
                if let Some(kind) = classify_gate(name) {
                    let n = kind.input_count();
                    let mut inputs_nodes = Vec::with_capacity(n);
                    for pin in 0..n as u32 {
                        let node = circuit.pin_node.get(&(c.id, pin)).copied();
                        if let Some(node) = node {
                            if node != 0 {
                                touched[node] = true;
                            }
                        }
                        inputs_nodes.push(node.filter(|&x| x != 0));
                    }
                    let out_count = kind.output_count();
                    let mut outputs = Vec::with_capacity(out_count);
                    for k in 0..out_count {
                        let pin = (n + k) as u32;
                        let out_node = circuit
                            .pin_node
                            .get(&(c.id, pin))
                            .copied()
                            .filter(|&x| x != 0);
                        if let Some(node) = out_node {
                            touched[node] = true;
                        }
                        outputs.push(out_node);
                    }
                    gates.push(Gate {
                        ref_id: if c.ref_id.is_empty() {
                            format!("U#{}", c.id)
                        } else {
                            c.ref_id.clone()
                        },
                        kind,
                        inputs: inputs_nodes,
                        outputs,
                    });
                    continue;
                }
                // Sequential / arithmetic cells not implemented yet.
                if !unsupported.contains(&up) {
                    unsupported.push(up);
                }
            }
            ElementKind::Instrument(7) => {
                // Logic Analyzer: only pins actually attached to a wire are
                // observer channels; unconnected pins must not appear as flat traces.
                let mut pins = pins_of_element(&circuit, c.id);
                pins.retain(|p| wired_pins.contains(&(c.id, *p)));
                let base = if c.ref_id.is_empty() {
                    format!("LogicAnalyzer#{}", c.id)
                } else {
                    c.ref_id.clone()
                };
                for pin in pins {
                    if let Some(&node) = circuit.pin_node.get(&(c.id, pin)) {
                        if node != 0 {
                            touched[node] = true;
                        }
                        probes.push(DigitalSignal {
                            element: c.id,
                            pin,
                            label: format!("{base} · pin {pin}"),
                            kind: SignalKind::Probe,
                            value: false,
                            node,
                        });
                    }
                }
            }
            _ => {}
        }
    }
    for u in unsupported {
        warnings.push(format!(
            "DIGITAL:{u}: sequential/arithmetic cells are not supported yet"
        ));
    }

    // Iterative logic evaluation (Gauss-Seidel style in-place updates).
    let mut net_state = vec![false; n_nodes];
    let mut settled = false;
    let mut iterations = 0usize;
    for iter in 0..200 {
        iterations = iter + 1;
        let mut changed = false;
        for n in 0..n_nodes {
            if let Some(v) = drivers[n] {
                if net_state[n] != v {
                    net_state[n] = v;
                    changed = true;
                }
            }
        }
        for g in &gates {
            let ins: Vec<bool> = g
                .inputs
                .iter()
                .map(|o| o.map(|n| net_state[n]).unwrap_or(false))
                .collect();
            let vals = g.kind.eval(&ins);
            for (k, val) in vals.into_iter().enumerate() {
                let Some(outn) = g.outputs.get(k).copied().flatten() else {
                    continue;
                };
                if outn != 0 && outn < n_nodes && net_state[outn] != val {
                    if let Some(d) = drivers[outn] {
                        if d != val && iter == 0 {
                            warnings.push(format!(
                                "{}: gate output conflicts with a digital input driver on one net",
                                g.ref_id
                            ));
                        }
                    } else {
                        net_state[outn] = val;
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            settled = true;
            break;
        }
    }
    if !settled {
        warnings.push(
            "digital circuit did not settle after 200 iterations (feedback / sequential logic?)"
                .into(),
        );
    }

    for p in &mut probes {
        p.value = p.node != 0 && p.node < n_nodes && net_state[p.node];
    }
    for i in &mut inputs {
        i.value = i.node != 0 && i.node < n_nodes && net_state[i.node];
    }
    let net_states: Vec<Option<bool>> = (0..n_nodes)
        .map(|n| if touched[n] { Some(net_state[n]) } else { None })
        .collect();

    Ok(DigitalResult {
        inputs,
        probes,
        net_states,
        warnings,
        iterations,
        settled,
    })
}

#[derive(Debug, Clone, thiserror::Error)]
#[error("digital simulation error: {0}")]
pub struct DigitalSignalError(pub String);
