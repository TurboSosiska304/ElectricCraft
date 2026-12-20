//! Build a fresh `Project_5_1` EWB document from the schematic model.
//!
//! Used when exporting an edited schematic back to `.ewb`. The generated tree
//! follows the minimal structure of a blank EWB 5.12 circuit with `Elements`
//! and `Wires` populated from [`ec_core::Schematic`].

use crate::doc::{Block, Document, Node, CRLF};
use ec_core::model::{ElementKind, Point, Schematic};

fn pad(n: usize) -> String {
    " ".repeat(n)
}

fn block(indent: usize, name: &str, children: Vec<Node>) -> Block {
    let p = pad(indent);
    Block {
        header: format!("{p}{name} "),
        open: format!("{p}{{ "),
        children,
        close: format!("{p}}}"),
    }
}

fn field(indent: usize, text: &str) -> Node {
    Node::Line(format!("{}{} ", pad(indent), text))
}

fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn fmt_float(v: f64) -> String {
    if v == 0.0 {
        return "0".to_string();
    }
    if !v.is_finite() {
        return "0".to_string();
    }
    let a = v.abs();
    if a < 1e-6 || a >= 1e9 {
        let s = format!("{v:e}");
        // Rust prints `1e-6`; EWB accepts plain scientific notation.
        return s;
    }
    let mut s = format!("{v:.6}");
    while s.contains('.') && s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    if s == "-0" {
        s = "0".into();
    }
    s
}

fn list_ints(v: &[i64]) -> String {
    v.iter()
        .map(|x| x.to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

fn list_floats(v: &[f64]) -> String {
    v.iter()
        .map(|x| fmt_float(*x))
        .collect::<Vec<_>>()
        .join(" ")
}

fn element_block(c: &ec_core::Component) -> Block {
    let ind = 6usize; // fields at 8 spaces
    let f = ind + 2;
    let mut children: Vec<Node> = Vec::new();
    match &c.kind {
        ElementKind::Builtin(pn) => {
            children.push(field(f, &format!("PartNum i {pn}")));
            children.push(field(
                f,
                &format!(
                    "Position i:3 {} {} {}",
                    c.rotation, c.position.x, c.position.y
                ),
            ));
            if !c.values.is_empty() {
                children.push(field(
                    f,
                    &format!("Value r:{} {}", c.values.len(), list_floats(&c.values)),
                ));
            }
            let units = if c.model_units.is_empty() {
                vec![0]
            } else {
                c.model_units.clone()
            };
            children.push(field(
                f,
                &format!("ModelUnits i:{} {}", units.len(), list_ints(&units)),
            ));
            let common = block(
                f,
                "Common",
                vec![field(f + 2, &format!("RefID A {}", quote(&c.ref_id)))],
            );
            children.push(Node::Block(common));
            if *pn != 39 {
                children.push(field(
                    f,
                    &format!("ModelName R {}", quote(&c.model_name)),
                ));
            }
            children.push(field(f, &format!("Status i {}", c.status)));
            if *pn == 39 {
                children.push(field(f, "m_tptrElem A \"\""));
                children.push(field(f, "m_flags i 0"));
                children.push(field(f, "m_i_cond r 0"));
                children.push(field(f, "m_i_nri r 0"));
            }
        }
        ElementKind::External { library, name } => {
            let full = if library.is_empty() {
                name.clone()
            } else {
                format!("{library}:{name}")
            };
            children.push(field(f, &format!("Name R {}", quote(&full))));
            children.push(field(
                f,
                &format!(
                    "Position i:3 {} {} {}",
                    c.rotation, c.position.x, c.position.y
                ),
            ));
            if !c.values.is_empty() {
                children.push(field(
                    f,
                    &format!("Value r:{} {}", c.values.len(), list_floats(&c.values)),
                ));
            }
            let units = if c.model_units.is_empty() {
                vec![0]
            } else {
                c.model_units.clone()
            };
            children.push(field(
                f,
                &format!("ModelUnits i:{} {}", units.len(), list_ints(&units)),
            ));
            let common = block(
                f,
                "Common",
                vec![field(f + 2, &format!("RefID A {}", quote(&c.ref_id)))],
            );
            children.push(Node::Block(common));
            children.push(field(f, "Data R \"\""));
            children.push(field(
                f,
                &format!("ModelName R {}", quote(&c.model_name)),
            ));
            children.push(field(f, &format!("Status i {}", c.status)));
        }
        ElementKind::Instrument(pn) => {
            children.push(field(f, &format!("PartNum i {pn}")));
            children.push(field(
                f,
                &format!(
                    "Pos i:3 {} {} {}",
                    c.rotation, c.position.x, c.position.y
                ),
            ));
        }
        ElementKind::Macro { name } => {
            children.push(field(f, &format!("Name R {}", quote(name))));
            children.push(field(
                f,
                &format!(
                    "Bounds i:4 -1 0 {} {}",
                    c.position.x + 21,
                    c.position.y + 21
                ),
            ));
            let pins = c.pins.clone().unwrap_or_default();
            for (pin, dx, dy) in pins {
                children.push(field(
                    f,
                    &format!("Terminal i:4 {pin} 2 {dx} {dy}"),
                ));
            }
            children.push(field(f, "Terminal i:4 0 0 0 0"));
            let common = block(
                f,
                "Common",
                vec![field(f + 2, &format!("RefID A {}", quote(&c.ref_id)))],
            );
            children.push(Node::Block(common));
        }
    }
    let name = match &c.kind {
        ElementKind::Builtin(_) => "Comp",
        ElementKind::External { .. } => "ExtComp",
        ElementKind::Instrument(_) => "Instrument",
        ElementKind::Macro { .. } => "MacroIcon",
    };
    block(ind, name, children)
}

fn wire_block(w: &ec_core::Wire) -> Block {
    let f = 8usize;
    let mut children: Vec<Node> = Vec::new();
    children.push(field(
        f,
        &format!(
            "pos i:4 {} {} {} {}",
            w.from.element, w.from.pin, w.to.element, w.to.pin
        ),
    ));
    if let Some(segs) = &w.segments {
        if !segs.is_empty() {
            let vals: Vec<String> = segs
                .iter()
                .flat_map(|(d, n)| [d.to_string(), n.to_string()])
                .collect();
            children.push(field(
                f,
                &format!("segs i:{} {}", vals.len(), vals.join(" ")),
            ));
        }
    }
    children.push(field(f, &format!("colour i {}", w.color)));
    children.push(field(f, &format!("wire_id i {}", w.wire_id)));
    children.push(field(f, &format!("node_p A {}", quote(&w.node))));
    children.push(field(f, &format!("x_factor r {}", fmt_float(w.x_factor))));
    children.push(field(f, &format!("y_factor r {}", fmt_float(w.y_factor))));
    block(6, "wire", children)
}

/// Build a complete `Project_5_1` document from a schematic model.
pub fn schematic_to_document(sch: &Schematic) -> Document {
    let mut elements_children: Vec<Node> = Vec::new();
    for c in &sch.components {
        elements_children.push(Node::Block(element_block(c)));
    }
    let mut wires_children: Vec<Node> = Vec::new();
    for w in &sch.wires {
        // The legacy .ewb container only represents wires pinned at both ends;
        // detached wires are preserved in .ecsch and omitted from .ewb export.
        if w.is_detached() {
            continue;
        }
        wires_children.push(Node::Block(wire_block(w)));
    }

    let font = |name: &str| -> Node {
        Node::Block(block(
            8,
            name,
            vec![
                field(10, "Name R \"Arial\""),
                field(10, "Size i -15"),
                field(10, "Type i 0"),
                field(10, "Color i 16711680"),
            ],
        ))
    };

    let preferences = block(
        4,
        "Preferences",
        vec![
            field(6, "Mode i 16"),
            field(6, "Info i:10 1 0 100 1 0 1 1 1 10485760 0"),
            field(6, "ShowNodes i 0"),
            Node::Block(block(6, "Fonts", vec![font("Label"), font("Model")])),
            Node::Block(block(
                6,
                "Wiring",
                vec![
                    field(8, "Manual i 0"),
                    field(8, "Auto i 1"),
                    field(8, "AutoModed i 0"),
                    field(8, "Reroute i 1"),
                    field(8, "Still i 0"),
                    field(8, "AutoDelete i 1"),
                ],
            )),
        ],
    );

    let circuit = block(
        2,
        "Circuit",
        vec![
            Node::Block(preferences),
            Node::Block(block(4, "Elements", elements_children)),
            Node::Block(block(4, "Wires", wires_children)),
        ],
    );

    let circuit_header = block(
        2,
        "CircuitHeader",
        vec![
            field(4, "InternalCircuitVersion i 511"),
            field(4, "ZoomFactor i 100"),
            Node::Block(block(
                4,
                "VersionSpecific",
                vec![
                    field(6, "SerialNo R \"\""),
                    field(6, "Version R \"Version 5.12\""),
                ],
            )),
            Node::Block(block(
                4,
                "Library",
                vec![field(6, "Name R \"$\"")],
            )),
            Node::Block(block(
                4,
                "PrintSettings",
                vec![
                    field(6, "Choices i:13 0 0 0 0 0 0 0 0 0 0 0 0 0"),
                    field(6, "WkSpacePageBrk i 0"),
                    field(6, "MacroPageBrk i 0"),
                    field(6, "PrintZoom i 2000"),
                ],
            )),
        ],
    );

    let root = block(0, "Project_5_1", vec![Node::Block(circuit_header), Node::Block(circuit)]);
    // A trailing CRLF matches application-produced documents.
    let _ = CRLF;
    Document {
        root,
        tail: vec![String::new()],
        leading: Vec::new(),
    }
}

/// Convenience helper: normalize points list for tests / callers.
pub fn points_bounds(pts: &[Point]) -> Option<(Point, Point)> {
    let mut it = pts.iter();
    let first = *it.next()?;
    let mut min = first;
    let mut max = first;
    for p in it {
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
    }
    Some((min, max))
}
