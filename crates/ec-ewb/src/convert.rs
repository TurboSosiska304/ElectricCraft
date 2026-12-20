//! Convert a parsed `Project_5_1` document into the ElectricCraft schematic model.

use crate::doc::{Block, Document};
use crate::EwbError;
use ec_core::{
    Component, ElementKind, Endpoint, InstrumentSettings, LogicAnalyzerSettings, Point, Schematic,
    Wire, WordGenSettings,
};

pub fn schematic_from_document(doc: &Document, description: &str, name: &str) -> Result<Schematic, EwbError> {
    let mut sch = Schematic {
        name: name.to_string(),
        description: description.to_string(),
        ..Default::default()
    };

    if let Some(elements) = doc.elements_block() {
        let mut idx = 0usize;
        for child in elements.blocks() {
            let block_name = child.name();
            if !matches!(
                block_name,
                "Comp" | "Instrument" | "ExtComp" | "MacroIcon"
            ) {
                continue;
            }
            let comp = parse_element(child, idx)?;
            sch.components.push(comp);
            idx += 1;
        }
    }

    if let Some(wires) = doc.wires_block() {
        for child in wires.blocks() {
            if !child.name().eq_ignore_ascii_case("wire") {
                continue;
            }
            if let Some(w) = parse_wire(child) {
                sch.wires.push(w);
            }
        }
    }

    sch.derive_pins();
    sch.instrument_settings = parse_instrument_settings(doc);
    Ok(sch)
}

fn repeated_field_ints(block: &Block, name: &str) -> Vec<i64> {
    let mut out = Vec::new();
    for child in &block.children {
        if let crate::doc::Node::Line(line) = child {
            if let Some(f) = crate::doc::parse_field_line(line) {
                if f.name == name {
                    for tok in f.raw.split_whitespace() {
                        if let Ok(v) = tok.parse::<i64>() {
                            out.push(v);
                        }
                    }
                }
            }
        }
    }
    out
}

fn parse_instrument_settings(doc: &Document) -> Option<InstrumentSettings> {
    let inst = doc.circuit()?.child("InstSettings")?;
    let mut settings = InstrumentSettings::default();
    if let Some(wg) = inst.child("WordGen") {
        let mut ws = WordGenSettings::default();
        if let Some(pat) = wg.child("Pattern") {
            ws.words = repeated_field_ints(pat, "V")
                .into_iter()
                .map(|v| v as u16)
                .collect();
            ws.initial = pat.field_i64("Initial").unwrap_or(0).clamp(0, u16::MAX as i64) as u16;
            ws.final_word = pat.field_i64("Final").unwrap_or(0).clamp(0, u16::MAX as i64) as u16;
        }
        settings.wordgen = Some(ws);
    }
    if let Some(la) = inst.child("LogicAnalyzer") {
        let mut ls = LogicAnalyzerSettings::default();
        ls.clocks_per_div = la.field_i64("ClksPerDiv").unwrap_or(0).clamp(0, 100000) as i32;
        ls.clock_mode = la.field_i64("ClockMode").unwrap_or(0) as i32;
        ls.values = la.field_ints("Values").unwrap_or_default();
        settings.logic_analyzer = Some(ls);
    }
    Some(settings)
}

fn parse_position(block: &Block) -> Point {
    let pos = block
        .field_ints("Position")
        .or_else(|| block.field_ints("Pos"))
        .unwrap_or_default();
    if pos.len() >= 3 {
        // Position is [rotation_code, x, y]
        Point::new(pos[1] as i32, pos[2] as i32)
    } else if pos.len() == 2 {
        Point::new(pos[0] as i32, pos[1] as i32)
    } else {
        Point::new(0, 0)
    }
}

fn parse_rotation(block: &Block) -> u8 {
    let pos = block
        .field_ints("Position")
        .or_else(|| block.field_ints("Pos"))
        .unwrap_or_default();
    if pos.len() >= 3 {
        pos[0] as u8
    } else {
        0
    }
}

fn parse_ref_id(block: &Block) -> String {
    block
        .child("Common")
        .and_then(|c| c.field_str("RefID"))
        .or_else(|| block.field_str("RefID"))
        .unwrap_or_default()
}

fn parse_element(block: &Block, id: usize) -> Result<Component, EwbError> {
    let is_macro_icon = block.name() == "MacroIcon";
    let kind = match block.name() {
        "Comp" => {
            let pn = block.field_i64("PartNum").unwrap_or(0) as u32;
            ElementKind::Builtin(pn)
        }
        "Instrument" => {
            let pn = block.field_i64("PartNum").unwrap_or(0) as u32;
            ElementKind::Instrument(pn)
        }
        "ExtComp" => {
            let full = block.field_str("Name").unwrap_or_default();
            let (library, name) = match full.split_once(':') {
                Some((l, n)) => (l.to_string(), n.to_string()),
                None => (String::new(), full),
            };
            ElementKind::External { library, name }
        }
        "MacroIcon" => ElementKind::Macro {
            name: block.field_str("Name").unwrap_or_default(),
        },
        other => {
            return Err(EwbError::Document(format!(
                "unexpected element block {other:?}"
            )))
        }
    };

    let mut extra = Vec::new();
    for child in &block.children {
        if let crate::doc::Node::Line(line) = child {
            if let Some(f) = crate::doc::parse_field_line(line) {
                if matches!(
                    f.name.as_str(),
                    "m_tptrElem" | "m_flags" | "m_i_cond" | "m_i_ni" | "m_i_nri" | "Data"
                ) && !f.raw.is_empty()
                {
                    extra.push((f.name, f.raw));
                }
            }
        }
    }
    // Legacy ExtComp records (notably ANALOG:pot in 555VAR) store RefID at
    // top level instead of in Common; EWB renders it as an extra blue label.
    if block.name() == "ExtComp"
        && block.child("Common").is_none()
        && block.field_str("RefID").is_some()
    {
        extra.push(("legacy_top_ref".to_string(), "1".to_string()));
    }

    // MacroIcon stores its placement in Bounds [x1,y1,x2,y2]: the icon anchor
    // is (x2-21, y2-21), and each Terminal line is [pin, dir, dx, dy].
    let mut macro_position = None;
    let mut macro_pins = None;
    if is_macro_icon {
        let bounds = block.field_ints("Bounds").unwrap_or_default();
        if bounds.len() >= 4 {
            macro_position = Some(Point::new(
                bounds[2] as i32 - 21,
                bounds[3] as i32 - 21,
            ));
        }
        let raw = repeated_field_ints(block, "Terminal");
        let mut pins: Vec<(u32, i32, i32)> = raw
            .chunks_exact(4)
            .filter(|t| *t != [0, 0, 0, 0])
            .map(|t| (t[0] as u32, t[2] as i32, t[3] as i32))
            .collect();
        pins.sort_by_key(|(p, _, _)| *p);
        macro_pins = Some(pins);
    }

    Ok(Component {
        id,
        kind,
        ref_id: parse_ref_id(block),
        position: macro_position.unwrap_or_else(|| parse_position(block)),
        rotation: parse_rotation(block),
        pins: macro_pins,
        values: block.field_floats("Value").unwrap_or_default(),
        model_units: block.field_ints("ModelUnits").unwrap_or_default(),
        model_name: block.field_str("ModelName").unwrap_or_default(),
        label: block.field_str("Label"),
        status: block.field_i64("Status").unwrap_or(0) as i32,
        extra,
    })
}

fn parse_wire(block: &Block) -> Option<Wire> {
    let pos = block.field_ints("pos")?;
    if pos.len() < 4 {
        return None;
    }
    let segments = block.field_ints("segs").map(|v| {
        v.chunks_exact(2)
            .map(|p| (p[0] as u8, p[1] as i32))
            .collect::<Vec<_>>()
    });
    Some(Wire {
        from: Endpoint {
            element: pos[0] as usize,
            pin: pos[1] as u32,
        },
        to: Endpoint {
            element: pos[2] as usize,
            pin: pos[3] as u32,
        },
        free_from: None,
        free_to: None,
        segments,
        color: block.field_i64("colour").unwrap_or(0) as u32,
        custom_color: None,
        wire_id: block.field_i64("wire_id").unwrap_or(0) as i32,
        node: block.field_str("node_p").unwrap_or_default(),
        x_factor: block.field_f64("x_factor").unwrap_or(1.0),
        y_factor: block.field_f64("y_factor").unwrap_or(1.0),
    })
}
