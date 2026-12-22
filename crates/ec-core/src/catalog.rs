//! Component catalog for Electronics Workbench 5.12 built-in parts (PartNum 0..39).
//!
//! The catalog carries names, reference designator prefixes and the pin offset
//! table recovered from application-produced `.ewb` files.

/// Static description of a built-in EWB component.
#[derive(Debug, Clone, Copy)]
pub struct PartInfo {
    pub partnum: u32,
    /// Internal EWB name, e.g. `RESISTOR`.
    pub name: &'static str,
    /// Reference designator prefix, e.g. `R`.
    pub ref_prefix: &'static str,
    /// Human readable English description.
    pub description: &'static str,
    /// Preferred palette group.
    pub group: PartGroup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PartGroup {
    Sources,
    Basic,
    Diodes,
    Transistors,
    Analog,
    Digital,
    Indicators,
    Controls,
    Instruments,
}

impl PartGroup {
    pub const ALL: [PartGroup; 9] = [
        PartGroup::Sources,
        PartGroup::Basic,
        PartGroup::Diodes,
        PartGroup::Transistors,
        PartGroup::Analog,
        PartGroup::Digital,
        PartGroup::Indicators,
        PartGroup::Controls,
        PartGroup::Instruments,
    ];

    pub fn title(self) -> &'static str {
        match self {
            PartGroup::Sources => "Sources",
            PartGroup::Basic => "Basic",
            PartGroup::Diodes => "Diodes",
            PartGroup::Transistors => "Transistors",
            PartGroup::Analog => "Analog ICs",
            PartGroup::Digital => "Digital",
            PartGroup::Indicators => "Indicators",
            PartGroup::Controls => "Controls",
            PartGroup::Instruments => "Instruments",
        }
    }
}

/// All 40 built-in EWB parts.
pub const PARTS: [PartInfo; 40] = [
    PartInfo { partnum: 0, name: "AC_VOLTAGE_SOURCE", ref_prefix: "V", description: "AC voltage source", group: PartGroup::Sources },
    PartInfo { partnum: 1, name: "RESISTOR", ref_prefix: "R", description: "Resistor", group: PartGroup::Basic },
    PartInfo { partnum: 2, name: "BATTERY", ref_prefix: "V", description: "Battery / DC voltage source", group: PartGroup::Sources },
    PartInfo { partnum: 3, name: "CAPACITOR", ref_prefix: "C", description: "Capacitor", group: PartGroup::Basic },
    PartInfo { partnum: 4, name: "DIODE", ref_prefix: "D", description: "Diode", group: PartGroup::Diodes },
    PartInfo { partnum: 5, name: "NPN_TRANSISTOR", ref_prefix: "Q", description: "NPN transistor", group: PartGroup::Transistors },
    PartInfo { partnum: 6, name: "INDUCTOR", ref_prefix: "L", description: "Inductor", group: PartGroup::Basic },
    PartInfo { partnum: 7, name: "AC_CURRENT_SOURCE", ref_prefix: "I", description: "AC current source", group: PartGroup::Sources },
    PartInfo { partnum: 8, name: "GROUND", ref_prefix: "0", description: "Ground", group: PartGroup::Sources },
    PartInfo { partnum: 9, name: "CONNECTOR", ref_prefix: "CONN", description: "Connector", group: PartGroup::Basic },
    PartInfo { partnum: 10, name: "DC_CURRENT_SOURCE", ref_prefix: "I", description: "DC current source", group: PartGroup::Sources },
    PartInfo { partnum: 11, name: "PNP_TRANSISTOR", ref_prefix: "Q", description: "PNP transistor", group: PartGroup::Transistors },
    PartInfo { partnum: 12, name: "AMMETER", ref_prefix: "M", description: "Ammeter", group: PartGroup::Indicators },
    PartInfo { partnum: 13, name: "VOLTMETER", ref_prefix: "M", description: "Voltmeter", group: PartGroup::Indicators },
    PartInfo { partnum: 14, name: "TRANSFORMER", ref_prefix: "T", description: "Transformer", group: PartGroup::Basic },
    PartInfo { partnum: 15, name: "OPAMP", ref_prefix: "AR", description: "Operational amplifier", group: PartGroup::Analog },
    PartInfo { partnum: 16, name: "ZENER_DIODE", ref_prefix: "D", description: "Zener diode", group: PartGroup::Diodes },
    PartInfo { partnum: 17, name: "LED", ref_prefix: "D", description: "Light-emitting diode", group: PartGroup::Diodes },
    PartInfo { partnum: 18, name: "BULB", ref_prefix: "R", description: "Bulb", group: PartGroup::Indicators },
    PartInfo { partnum: 19, name: "FUSE", ref_prefix: "R", description: "Fuse", group: PartGroup::Basic },
    PartInfo { partnum: 20, name: "RELAY", ref_prefix: "R", description: "Relay", group: PartGroup::Controls },
    PartInfo { partnum: 21, name: "TIME_DELAY_SWITCH", ref_prefix: "S", description: "Time-delay switch", group: PartGroup::Controls },
    PartInfo { partnum: 22, name: "N_CHANNEL_JFET", ref_prefix: "Q", description: "N-channel JFET", group: PartGroup::Transistors },
    PartInfo { partnum: 23, name: "P_CHANNEL_JFET", ref_prefix: "Q", description: "P-channel JFET", group: PartGroup::Transistors },
    PartInfo { partnum: 24, name: "3_TERMINAL_DEPLETION_N_MOSFET", ref_prefix: "Q", description: "3-terminal depletion N-MOSFET", group: PartGroup::Transistors },
    PartInfo { partnum: 25, name: "3_TERMINAL_DEPLETION_P_MOSFET", ref_prefix: "Q", description: "3-terminal depletion P-MOSFET", group: PartGroup::Transistors },
    PartInfo { partnum: 26, name: "4_TERMINAL_DEPLETION_N_MOSFET", ref_prefix: "Q", description: "4-terminal depletion N-MOSFET", group: PartGroup::Transistors },
    PartInfo { partnum: 27, name: "4_TERMINAL_DEPLETION_P_MOSFET", ref_prefix: "Q", description: "4-terminal depletion P-MOSFET", group: PartGroup::Transistors },
    PartInfo { partnum: 28, name: "3_TERMINAL_ENHANCEMENT_N_MOSFET", ref_prefix: "Q", description: "3-terminal enhancement N-MOSFET", group: PartGroup::Transistors },
    PartInfo { partnum: 29, name: "3_TERMINAL_ENHANCEMENT_P_MOSFET", ref_prefix: "Q", description: "3-terminal enhancement P-MOSFET", group: PartGroup::Transistors },
    PartInfo { partnum: 30, name: "4_TERMINAL_ENHANCEMENT_N_MOSFET", ref_prefix: "Q", description: "4-terminal enhancement N-MOSFET", group: PartGroup::Transistors },
    PartInfo { partnum: 31, name: "4_TERMINAL_ENHANCEMENT_P_MOSFET", ref_prefix: "Q", description: "4-terminal enhancement P-MOSFET", group: PartGroup::Transistors },
    PartInfo { partnum: 32, name: "VOLTAGE_CONTROLLED_VOLTAGE_SOURCE", ref_prefix: "V", description: "Voltage-controlled voltage source", group: PartGroup::Sources },
    PartInfo { partnum: 33, name: "CURRENT_CONTROLLED_CURRENT_SOURCE", ref_prefix: "I", description: "Current-controlled current source", group: PartGroup::Sources },
    PartInfo { partnum: 34, name: "VOLTAGE_CONTROLLED_CURRENT_SOURCE", ref_prefix: "I", description: "Voltage-controlled current source", group: PartGroup::Sources },
    PartInfo { partnum: 35, name: "CURRENT_CONTROLLED_VOLTAGE_SOURCE", ref_prefix: "V", description: "Current-controlled voltage source", group: PartGroup::Sources },
    PartInfo { partnum: 36, name: "VOLTAGE_CONTROLLED_SWITCH", ref_prefix: "S", description: "Voltage-controlled switch", group: PartGroup::Controls },
    PartInfo { partnum: 37, name: "CURRENT_CONTROLLED_SWITCH", ref_prefix: "S", description: "Current-controlled switch", group: PartGroup::Controls },
    PartInfo { partnum: 38, name: "SWITCH", ref_prefix: "S", description: "Switch", group: PartGroup::Controls },
    PartInfo { partnum: 39, name: "NODE", ref_prefix: "", description: "Node / junction marker", group: PartGroup::Basic },
];

pub fn part_info(partnum: u32) -> Option<&'static PartInfo> {
    PARTS.get(partnum as usize)
}

pub fn part_name(partnum: u32) -> &'static str {
    part_info(partnum).map(|p| p.name).unwrap_or("UNKNOWN")
}

/// Pin offsets `(pin, dx, dy)` relative to the element position, keyed by
/// `(partnum, rotation_code)`. Only combinations observed in application
/// produced files are present.
pub fn pin_offsets(partnum: u32, rotation: u8) -> Option<&'static [(u32, i32, i32)]> {
    if let Some(pins) = crate::wave4_a::builtin_pin_offsets(partnum, rotation)
        .or_else(|| crate::wave4_b::builtin_pin_offsets(partnum, rotation))
        .or_else(|| crate::wave4_c::builtin_pin_offsets(partnum, rotation))
    {
        return Some(pins);
    }
    let pins: &'static [(u32, i32, i32)] = match (partnum, rotation) {
        (0, 0) | (0, 2) => &[(0, 0, 40), (1, 0, -20)],
        (0, 1) => &[(0, -20, 0), (1, 40, 0)],
        (0, 4) | (0, 6) => &[(0, 0, -20), (1, 0, 40)],
        (0, 7) => &[(0, 40, 0), (1, -20, 0)],
        (1, 0) | (1, 4) => &[(0, -20, -10), (1, 40, -10)],
        (1, 1) => &[(0, -10, -20), (1, -10, 40)],
        (1, 5) | (1, 7) => &[(0, -10, 40), (1, -10, -20)],
        (2, 0) => &[(0, 0, 30), (1, 0, -20)],
        (2, 1) | (2, 5) => &[(0, -20, 0), (1, 30, 0)],
        (2, 2) => &[(0, 0, 30), (1, 0, -20)],
        (2, 3) | (2, 7) => &[(0, 30, 0), (1, -20, 0)],
        (2, 6) => &[(0, 0, -20), (1, 0, 30)],
        (3, 0) => &[(0, -20, 0), (1, 10, 0)],
        (3, 1) => &[(0, 0, -20), (1, 0, 10)],
        (3, 2) => &[(0, 10, 0), (1, -20, 0)],
        (3, 5) | (3, 7) => &[(0, 0, 10), (1, 0, -20)],
        (7, 0) => &[(0, 0, -20), (1, 0, 40)],
        (7, 6) => &[(0, 0, 40), (1, 0, -20)],
        (4, 0) => &[(0, -20, 0), (1, 20, 0)],
        (4, 1) => &[(0, 0, -20), (1, 0, 20)],
        (4, 2) => &[(0, 20, 0), (1, -20, 0)],
        (4, 7) => &[(0, 0, 20), (1, 0, -20)],
        (5, 0) => &[(0, -20, 10), (1, 10, 40), (2, 10, -20)],
        (5, 2) => &[(0, 10, 10), (1, -20, 40), (2, -20, -20)],
        (6, 0) => &[(0, -20, -20), (1, 40, -20)],
        (8, 0) | (8, 6) => &[(0, 0, 20)],
        (5, 1) => &[(0, 10, -20), (1, -20, 10), (2, 40, 10)],
        (5, 5) => &[(0, 10, 10), (1, -20, -20), (2, 40, -20)],
        (9, 0) => &[(0, -20, -10), (1, -15, -5), (2, -10, -10), (3, -15, -15)],
        (9, 2) => &[(0, -10, -10), (1, -15, -5), (2, -20, -10), (3, -15, -15)],
        (9, 3) => &[(0, -10, -20), (1, -5, -15), (2, -10, -10), (3, -15, -15)],
        (9, 4) => &[(0, -20, -10), (1, -15, -15), (2, -10, -10), (3, -15, -5)],
        (9, 5) => &[(0, -10, -10), (1, -5, -15), (2, -10, -20), (3, -15, -15)],
        (11, 0) => &[(0, -20, 10), (1, 10, -20), (2, 10, 40)],
        (11, 2) => &[(0, 10, 10), (1, -20, -20), (2, -20, 40)],
        (11, 5) => &[(0, 10, 10), (1, -20, -20), (2, 40, -20)],
        (12, 0) => &[(0, 120, 0), (1, -20, 0)],
        (12, 6) => &[(0, -20, 0), (1, 120, 0)],
        (12, 7) => &[(0, 40, -20), (1, 40, 40)],
        (13, 0) => &[(0, 40, -20), (1, 40, 40)],
        (13, 1) => &[(0, 120, 0), (1, -20, 0)],
        (16, 0) => &[(0, -20, 0), (1, 20, 0)],
        (16, 1) => &[(0, 0, -20), (1, 0, 20)],
        (16, 7) => &[(0, 0, 20), (1, 0, -20)],
        (17, 0) => &[(0, -20, 0), (1, 20, 0)],
        (15, 0) => &[(0, -20, 0), (1, -20, 20), (2, 50, 10)],
        (15, 4) => &[(0, -20, 20), (1, -20, 0), (2, 50, 10)],
        (17, 2) => &[(0, 30, 0), (1, -10, 0)],
        (17, 7) => &[(0, 0, 30), (1, 0, -10)],
        (14, 0) => &[(0, -20, 20), (1, -20, -20), (2, 20, 20), (3, 20, -20)],
        (18, 0) => &[(0, -20, -10), (1, 30, -10)],
        (18, 3) => &[(0, -10, -20), (1, -10, 30)],
        (20, 0) => &[(0, -20, 50), (1, -20, 30), (2, -20, 0), (3, -20, 10)],
        (21, 0) => &[(0, -20, 0), (1, 30, 0), (2, 30, 10)],
        // JFET / 3-terminal MOSFET family (22,23,24,25,28,29) shares exact
        // EWB pin geometry across all 8 orientation codes.
        (22 | 23 | 24 | 25 | 28 | 29, 0) => &[(0, -20, -10), (1, 20, 40), (2, 20, -20)],
        (22 | 23 | 24 | 25 | 28 | 29, 1) => &[(0, 30, -20), (1, -20, 20), (2, 40, 20)],
        (22 | 23 | 24 | 25 | 28 | 29, 2) => &[(0, 20, -10), (1, -20, 40), (2, -20, -20)],
        (22 | 23 | 24 | 25 | 28 | 29, 3) => &[(0, -10, -20), (1, 40, 20), (2, -20, 20)],
        (22 | 23 | 24 | 25 | 28 | 29, 4) => &[(0, -20, 30), (1, 20, -20), (2, 20, 40)],
        (22 | 23 | 24 | 25 | 28 | 29, 5) => &[(0, 30, 20), (1, -20, -20), (2, 40, -20)],
        (22 | 23 | 24 | 25 | 28 | 29, 6) => &[(0, 20, 30), (1, -20, -20), (2, -20, 40)],
        (22 | 23 | 24 | 25 | 28 | 29, 7) => &[(0, -10, 20), (1, 40, -20), (2, -20, -20)],
        // 4-terminal MOSFET family (26/27/30/31): gate, drain, source, bulk.
        (26 | 27 | 30 | 31, 0) => &[(0, -20, -10), (1, 20, 40), (2, 20, -20), (3, 20, 10)],
        (26 | 27 | 30 | 31, 1) => &[(0, 30, -20), (1, -20, 20), (2, 40, 20), (3, 10, 20)],
        (26 | 27 | 30 | 31, 2) => &[(0, 20, -10), (1, -20, 40), (2, -20, -20), (3, -20, 10)],
        (26 | 27 | 30 | 31, 3) => &[(0, -10, -20), (1, 40, 20), (2, -20, 20), (3, 10, 20)],
        (26 | 27 | 30 | 31, 4) => &[(0, -20, 30), (1, 20, -20), (2, 20, 40), (3, 20, 10)],
        (26 | 27 | 30 | 31, 5) => &[(0, 30, 20), (1, -20, -20), (2, 40, -20), (3, 10, -20)],
        (26 | 27 | 30 | 31, 6) => &[(0, 20, 30), (1, -20, -20), (2, -20, 40), (3, -20, 10)],
        (26 | 27 | 30 | 31, 7) => &[(0, -10, 20), (1, 40, -20), (2, -20, -20), (3, 10, -20)],
        (35, 0) => &[(0, -10, 40), (1, -10, -20), (2, 30, -20), (3, 30, 40)],
        (35, 1) => &[(0, -19, -10), (1, 41, -10), (2, 41, 30), (3, -19, 30)],
        (35, 2) => &[(0, 40, 41), (1, 40, -20), (2, 0, -20), (3, 0, 41)],
        (35, 3) => &[(0, 41, -10), (1, -19, -10), (2, -19, 30), (3, 41, 30)],
        (35, 4) => &[(0, -10, -20), (1, -10, 41), (2, 30, 41), (3, 30, -20)],
        (35, 5) => &[(0, -19, 40), (1, 41, 40), (2, 41, 0), (3, -19, 0)],
        (35, 6) => &[(0, 40, -20), (1, 40, 41), (2, 0, 41), (3, 0, -20)],
        (35, 7) => &[(0, 41, 40), (1, -19, 40), (2, -19, 0), (3, 41, 0)],
        (38, 0) => &[(0, -20, 0), (1, 30, -10), (2, 30, 10)],
        (38, 1) => &[(0, 0, -20), (1, 10, 30)],
        // SPDT switch variants used in the lr2 labs (common on the right,
        // two throws on the left; rotation 2/6 mirror the throw order).
        (38, 2) => &[(0, 30, 0), (1, -20, -10), (2, -20, 10)],
        (38, 6) => &[(0, 30, 0), (1, -20, 10), (2, -20, -10)],
        (38, 7) => &[(0, 0, 30), (1, -10, -20), (2, 10, -20)],
        (39, 0) => &[(0, 0, 0)],
        _ => return None,
    };
    Some(pins)
}

/// Instruments shipped with EWB (`Instrument` blocks). Their PartNum space is
/// separate from built-in components.
pub fn instrument_name(partnum: u32) -> &'static str {
    match partnum {
        2 => "Function Generator",
        3 => "MultiMeter",
        4 => "Oscilloscope",
        5 => "Bode Plotter",
        6 => "Word Generator",
        7 => "Logic Analyzer",
        8 => "Logic Converter",
        _ => "Instrument",
    }
}

/// Format a number in engineering notation with SI prefix.
///
/// `unit` is the base unit symbol (e.g. "Ω", "F", "V").
pub fn format_si(value: f64, unit: &str) -> String {
    if !value.is_finite() {
        return format!("{value} {unit}");
    }
    if value == 0.0 {
        return format!("0 {unit}");
    }
    let abs = value.abs();
    let prefixes: [(f64, &str); 8] = [
        (1e9, "G"),
        (1e6, "M"),
        (1e3, "k"),
        (1.0, ""),
        (1e-3, "m"),
        (1e-6, "µ"),
        (1e-9, "n"),
        (1e-12, "p"),
    ];
    // Choose the largest prefix not exceeding the magnitude (within 1..1000 range).
    let (scale, prefix) = prefixes
        .iter()
        .find(|(s, _)| abs >= *s * 0.999_999)
        .copied()
        .unwrap_or((1e-12, "p"));
    let v = value / scale;
    let s = if (v - v.round()).abs() < 1e-9 {
        format!("{}", v.round() as i64)
    } else {
        let mut s = format!("{v:.4}");
        while s.contains('.') && s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
        s
    };
    if unit.is_empty() {
        format!("{s}{prefix}")
    } else {
        format!("{s} {prefix}{unit}")
    }
}
