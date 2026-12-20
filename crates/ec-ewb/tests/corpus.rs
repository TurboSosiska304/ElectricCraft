use ec_core::ElementKind;
use ec_ewb::{decode, encode_document, import_bytes, import_file, Header};
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from("."))
}

fn collect_ewb(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_ewb(&p, out);
        } else if p
            .extension()
            .map(|e| e.eq_ignore_ascii_case("ewb"))
            .unwrap_or(false)
        {
            out.push(p);
        }
    }
}

#[test]
fn decode_full_ewb_corpus() {
    let root = repo_root();
    let ewb_dir = root.join("EWB512");
    if !ewb_dir.is_dir() {
        eprintln!("skipping: {} not found", ewb_dir.display());
        return;
    }
    let mut files = Vec::new();
    collect_ewb(&ewb_dir, &mut files);
    files.sort();
    assert!(files.len() >= 100, "expected the full EWB512 corpus, got {}", files.len());

    let mut ok = 0usize;
    let mut type1 = 0usize;
    let mut type2 = 0usize;
    let mut type0 = 0usize;
    let mut components = 0usize;
    let mut wires = 0usize;
    for f in &files {
        let raw = std::fs::read(f).unwrap();
        let imp = import_bytes(&raw, "test").unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        assert!(
            imp.document_roundtrip_exact,
            "document parse/serialize is not byte exact for {}",
            f.display()
        );
        match imp.decoded.header.encryption_type {
            0 => type0 += 1,
            1 => {
                type1 += 1;
                assert!(imp.decoded.checksum.is_none());
            }
            2 => {
                type2 += 1;
                assert_eq!(
                    imp.decoded.checksum_valid,
                    Some(true),
                    "checksum mismatch in {}",
                    f.display()
                );
            }
            other => panic!("unexpected encryption type {other}"),
        }
        components += imp.schematic.components.len();
        wires += imp.schematic.wires.len();
        ok += 1;
    }
    assert_eq!(ok, files.len());
    assert!(type1 >= 4, "expected EncryptionType 1 files, got {type1}");
    assert!(type2 >= 90, "expected EncryptionType 2 files, got {type2}");
    let _ = type0;
    assert!(components > 4000, "too few components parsed: {components}");
    assert!(wires > 4000, "too few wires parsed: {wires}");
}

#[test]
fn decode_course_labs() {
    let root = repo_root();
    let labs_dir = root.join("labs_for_tests");
    if !labs_dir.is_dir() {
        eprintln!("skipping: {} not found", labs_dir.display());
        return;
    }
    let mut files = Vec::new();
    collect_ewb(&labs_dir, &mut files);
    assert!(!files.is_empty());
    for f in &files {
        let imp = import_file(f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        assert!(imp.document_roundtrip_exact, "{}", f.display());
        if imp.decoded.header.encryption_type == 2 {
            assert_eq!(imp.decoded.checksum_valid, Some(true), "{}", f.display());
        }
        let sch = &imp.schematic;
        // Every wire with segments must produce a drawable polyline.
        for (i, w) in sch.wires.iter().enumerate() {
            if w.segments.is_some() {
                let pts = sch.wire_points(w);
                assert!(pts.len() >= 2, "{}: wire {i} has no points", f.display());
            }
        }
    }
}

#[test]
fn encryption_type_1_decodes() {
    let root = repo_root();
    let f = root.join("EWB512/CIRCUITS/555VAR.EWB");
    if !f.is_file() {
        return;
    }
    let raw = std::fs::read(&f).unwrap();
    let dec = decode(&raw).unwrap();
    assert_eq!(dec.header.encryption_type, 1);
    let text = dec.text();
    // EncryptionType 1 files in the EWB512 corpus use the older `Project` root.
    assert!(text.starts_with("Project"), "unexpected body: {:?}", &text[..40.min(text.len())]);
}

#[test]
fn encode_decode_roundtrip_type_2_and_0() {
    let root = repo_root();
    let f = root.join("EWB512/Лаба2.ewb");
    if !f.is_file() {
        return;
    }
    let imp = import_file(&f).unwrap();
    let doc_bytes = imp.decoded.document.clone();

    for enc_type in [2u8, 0u8] {
        let header = Header::canonical("ElectricCraft roundtrip test", enc_type);
        let encoded = encode_document(&doc_bytes, &header, enc_type).unwrap();
        let dec = decode(&encoded).unwrap();
        assert_eq!(dec.header.encryption_type, enc_type);
        assert_eq!(dec.header.description, "ElectricCraft roundtrip test");
        assert_eq!(dec.document, doc_bytes);
        if enc_type == 2 {
            assert_eq!(dec.checksum_valid, Some(true));
        }
    }

    // Preserve the original header (including a Latin-1 description) when re-encoding.
    let header = imp.decoded.header.with_encryption_type(2);
    let encoded = encode_document(&doc_bytes, &header, 2).unwrap();
    let imp2 = import_bytes(&encoded, "laba2").unwrap();
    assert_eq!(imp2.decoded.document, doc_bytes);
    assert_eq!(imp2.schematic.components.len(), imp.schematic.components.len());
    assert_eq!(imp2.schematic.wires.len(), imp.schematic.wires.len());
    assert!(imp2.document_roundtrip_exact);
}

#[test]
fn schematic_geometry_and_nets() {
    let root = repo_root();
    let f = root.join("EWB512/CIRCUITS/555-1.ewb");
    if !f.is_file() {
        return;
    }
    let imp = import_file(&f).unwrap();
    let sch = &imp.schematic;
    assert!(sch.components.len() > 20);
    assert_eq!(sch.wires.len(), 20);

    // Element 5 is ground at (2238, 549), pin 0 = (2238, 569).
    let g = &sch.components[5];
    assert!(matches!(g.kind, ElementKind::Builtin(8)));
    assert_eq!(g.pin_position(0), Some(ec_core::Point::new(2238, 569)));

    // First wire goes from that ground up to battery pin 1 at (2238, 729).
    let w = &sch.wires[0];
    assert_eq!((w.from.element, w.from.pin, w.to.element, w.to.pin), (5, 0, 8, 1));
    let pts = sch.wire_points(w);
    assert_eq!(pts.first(), Some(&ec_core::Point::new(2238, 569)));
    assert_eq!(pts.last(), Some(&ec_core::Point::new(2238, 729)));

    // R1 = 3.3 kΩ, C1 = 0.01 µF, V1 = 5 V as displayed by EWB.
    let r1 = sch.components.iter().find(|c| c.ref_id == "R1").unwrap();
    assert_eq!(r1.value_label().as_deref(), Some("3.3 k Ohm"));
    let c1 = sch.components.iter().find(|c| c.ref_id == "C1").unwrap();
    assert_eq!(c1.value_label().as_deref(), Some("0.01 uF"));
    let v1 = sch.components.iter().find(|c| c.ref_id == "V1").unwrap();
    assert_eq!(v1.value_label().as_deref(), Some("5 V"));

    // Nets are built and every pin appears in at most one net.
    let nets = sch.nets();
    assert!(!nets.is_empty());
    let mut seen = std::collections::HashSet::new();
    for n in &nets {
        for ep in &n.pins {
            assert!(seen.insert(*ep), "pin {ep:?} appears in two nets");
        }
    }
}

#[test]
fn builder_export_roundtrip() {
    use ec_core::edit::{make_component, snap_point};
    use ec_core::{ElementKind, Point, Schematic};
    use ec_ewb::builder::schematic_to_document;
    use ec_ewb::{export_schematic_ewb, Header};

    // Build a small schematic from scratch: battery + resistor + LED + wires.
    let mut sch = Schematic::default();
    let v = sch.add_builtin(2, Point::new(100, 100), 0);
    let r = sch.add_builtin(1, Point::new(200, 140), 0);
    let led = sch.add_builtin(17, Point::new(320, 140), 0);
    let gnd = sch.add_builtin(8, Point::new(100, 260), 0);
    assert_eq!(sch.components[v].ref_id, "V1");
    assert_eq!(sch.components[r].ref_id, "R1");
    assert!(sch.components[led].ref_id.starts_with('D'));
    assert_eq!(sch.components[gnd].ref_id, "0");
    assert_eq!(sch.components[r].value_label().as_deref(), Some("1 k Ohm"));

    let pv = sch.component_pins(v);
    let pr = sch.component_pins(r);
    let pl = sch.component_pins(led);
    let pg = sch.component_pins(gnd);
    assert_eq!(pv.len(), 2);
    assert_eq!(pr.len(), 2);
    assert!(pg.len() == 1);

    let w1 = sch.add_wire(
        ec_core::Endpoint { element: v, pin: pv[0].0 },
        ec_core::Endpoint { element: gnd, pin: pg[0].0 },
    );
    let w2 = sch.add_wire(
        ec_core::Endpoint { element: v, pin: pv[1].0 },
        ec_core::Endpoint { element: r, pin: pr[0].0 },
    );
    let w3 = sch.add_wire(
        ec_core::Endpoint { element: r, pin: pr[1].0 },
        ec_core::Endpoint { element: led, pin: pl[0].0 },
    );
    assert_eq!(sch.wires.len(), 3);
    for i in [w1, w2, w3] {
        let pts = sch.wire_points(&sch.wires[i]);
        assert!(pts.len() >= 2, "wire {i} has no points");
    }

    // Move, rotate and delete operations.
    let before = sch.components[r].clone();
    sch.translate_component(r, 20, -10);
    assert_eq!(sch.components[r].position, before.position.offset(20, -10));
    assert_eq!(sch.nets().len() >= 2, true);
    let pins_before = sch.components[r].effective_pins();
    sch.rotate_component(r);
    let pins_after = sch.components[r].effective_pins();
    assert_ne!(pins_before, pins_after);
    // Rotating 4 times restores the original pin offsets.
    for _ in 0..3 {
        sch.rotate_component(r);
    }
    assert_eq!(sch.components[r].effective_pins(), pins_before);

    // Remove a component: attached wires disappear and indices are remapped.
    let led_wire_count = sch
        .wires
        .iter()
        .filter(|w| w.from.element == led || w.to.element == led)
        .count();
    assert_eq!(led_wire_count, 1);
    let ncomp = sch.components.len();
    let nwires = sch.wires.len();
    sch.remove_component(led);
    assert_eq!(sch.components.len(), ncomp - 1);
    assert_eq!(sch.wires.len(), nwires - 1);
    for (i, c) in sch.components.iter().enumerate() {
        assert_eq!(c.id, i);
    }
    for w in &sch.wires {
        assert!(w.from.element < sch.components.len());
        assert!(w.to.element < sch.components.len());
    }

    // Document serialization roundtrip.
    let doc = schematic_to_document(&sch);
    let bytes = doc.to_bytes();
    let parsed = ec_ewb::Document::parse(&bytes).unwrap();
    assert_eq!(parsed.to_bytes(), bytes);

    // Export to .ewb and re-import.
    let header = Header::canonical("builder roundtrip", 2);
    let ewb_bytes = export_schematic_ewb(&sch, &header).unwrap();
    let imp = import_bytes(&ewb_bytes, "exported").unwrap();
    assert_eq!(imp.decoded.header.description, "builder roundtrip");
    assert_eq!(imp.decoded.checksum_valid, Some(true));
    assert!(imp.document_roundtrip_exact);
    assert_eq!(imp.schematic.components.len(), sch.components.len());
    assert_eq!(imp.schematic.wires.len(), sch.wires.len());
    for (a, b) in imp.schematic.components.iter().zip(sch.components.iter()) {
        assert_eq!(a.ref_id, b.ref_id);
        assert_eq!(a.position, b.position);
        assert_eq!(a.rotation, b.rotation);
        assert_eq!(a.kind, b.kind);
        assert_eq!(a.values, b.values);
        assert_eq!(a.model_units, b.model_units);
        assert!(matches!(a.kind, ElementKind::Builtin(_)));
    }
    for (a, b) in imp.schematic.wires.iter().zip(sch.wires.iter()) {
        assert_eq!(a.from, b.from);
        assert_eq!(a.to, b.to);
        assert_eq!(a.segments, b.segments);
    }
    let _ = make_component(1, 0, snap_point(Point::new(3, 7)), 1);

    // Native .ecsch project roundtrip (via JSON without derived pins).
    let json = ec_core::project::to_json(&sch, "builder roundtrip").unwrap();
    let (sch2, desc) = ec_core::project::from_json(&json).unwrap();
    assert_eq!(desc, "builder roundtrip");
    assert_eq!(sch2.components.len(), sch.components.len());
    assert_eq!(sch2.wires.len(), sch.wires.len());
    assert_eq!(sch2.components[r].pins, sch.components[r].pins);
    assert_eq!(sch2.components[r].position, sch.components[r].position);
}

#[test]
fn labs_wire_geometry_matches_pins() {
    let root = repo_root();
    let labs = root.join("labs_for_tests");
    if !labs.is_dir() {
        return;
    }
    let mut files = Vec::new();
    collect_ewb(&labs, &mut files);
    let mut wires_checked = 0usize;
    let mut mismatches = 0usize;
    let mut examples = Vec::new();
    for f in &files {
        let imp = import_file(f).unwrap();
        let sch = &imp.schematic;
        for (i, w) in sch.wires.iter().enumerate() {
            if w.segments.is_none() {
                continue;
            }
            let pts = sch.wire_points(w);
            if pts.len() < 2 {
                continue;
            }
            if (w.x_factor - 1.0).abs() > 0.02 || (w.y_factor - 1.0).abs() > 0.02 {
                continue;
            }
            wires_checked += 1;
            let pa = sch.pin_position(w.from.element, w.from.pin);
            let pb = sch.pin_position(w.to.element, w.to.pin);
            let (Some(pa), Some(pb)) = (pa, pb) else {
                mismatches += 1;
                if examples.len() < 6 {
                    examples.push(format!("{} wire {i}: missing pin", f.display()));
                }
                continue;
            };
            let d_start = ((pts[0].x - pa.x).abs() + (pts[0].y - pa.y).abs()) as f64;
            let last = *pts.last().unwrap();
            let d_end = ((last.x - pb.x).abs() + (last.y - pb.y).abs()) as f64;
            if d_start > 1.0 || d_end > 1.0 {
                mismatches += 1;
                if examples.len() < 10 {
                    let a = sch.element(w.from.element).map(|c| c.type_name()).unwrap_or_default();
                    let b = sch.element(w.to.element).map(|c| c.type_name()).unwrap_or_default();
                    examples.push(format!(
                        "{} wire {i}: {a}[{}].{} -> {b}[{}].{} start_err={d_start} end_err={d_end} pts0={:?} pa={:?} last={:?} pb={:?}",
                        f.file_name().unwrap().to_string_lossy(), w.from.element, w.from.pin, w.to.element, w.to.pin, pts[0], pa, last, pb
                    ));
                }
            }
        }
    }
    eprintln!("lab wire geometry: checked {wires_checked}, mismatches {mismatches}");
    for e in &examples {
        eprintln!("  {e}");
    }
    assert!(
        mismatches * 10 <= wires_checked.max(1),
        "{mismatches} of {wires_checked} lab wires do not match resolved pin geometry"
    );
}


#[test]
fn macro_icons_arithmetic_blocks_and_switch_geometry_resolve() {
    use ec_core::Point;
    use ec_ewb::import_file;
    // MacroIcon elements must occupy an element slot so wire indices stay aligned.
    let p7805 = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../EWB512/CIRCUITS/7805.ewb");
    if p7805.is_file() {
        let imp = import_file(&p7805).expect("7805 imports");
        let sch = &imp.schematic;
        assert_eq!(sch.components.len(), 23, "MacroIcon slot included");
        let m = &sch.components[4];
        assert!(matches!(&m.kind, ElementKind::Macro { name } if name == "7805"));
        assert_eq!(m.position, Point::new(1994, 766));
        assert_eq!(m.pins.as_ref().map(|p| p.len()), Some(3));
        for w in &sch.wires {
            let pts = sch.wire_points(w);
            assert!(pts.len() >= 2);
            assert_eq!(pts.first().copied(), sch.pin_position(w.from.element, w.from.pin));
            assert_eq!(pts.last().copied(), sch.pin_position(w.to.element, w.to.pin));
        }
    }
    // lr3_v26: HA/FA carry chain resolves and every route meets its pins.
    let p3 = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../labs_for_tests/lr3/lr3_v26.ewb");
    if p3.is_file() {
        let imp = import_file(&p3).expect("lr3_v26 imports");
        let sch = &imp.schematic;
        for w in &sch.wires {
            let pts = sch.wire_points(w);
            assert_eq!(pts.first().copied(), sch.pin_position(w.from.element, w.from.pin));
            assert_eq!(pts.last().copied(), sch.pin_position(w.to.element, w.to.pin));
        }
        // U1 HA pin 3 carries into U2 FA pin 2; 3 wires previously lacked both endpoints.
        let u1 = sch.components.iter().find(|c| c.ref_id == "U1").unwrap();
        let u2 = sch.components.iter().find(|c| c.ref_id == "U2").unwrap();
        assert!(u1.pin_position(3).is_some());
        assert!(u2.pin_position(2).is_some());
        assert!(u2.pin_position(4).is_some());
    }
    // lr2: SPDT switch pin 2 and Or6 shifted anchor.
    let p18 = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../labs_for_tests/lr2/varik18_6_na_1.ewb");
    if p18.is_file() {
        let imp = import_file(&p18).expect("lr2 variant 18 imports");
        let sch = &imp.schematic;
        let sw = sch.components.iter().find(|c| c.ref_id == "S1").expect("S1 switch");
        assert!(sw.pin_position(2).is_some(), "SPDT switch has pin 2");
        let or6 = sch
            .components
            .iter()
            .find(|c| matches!(&c.kind, ElementKind::External { name, .. } if name == "Or6"))
            .expect("Or6 gate");
        assert_eq!(or6.pin_position(0), Some(or6.position.offset(-20, 40)));
        assert_eq!(or6.pin_position(6), Some(or6.position.offset(30, 10)));
        for w in &sch.wires {
            let pts = sch.wire_points(w);
            assert_eq!(pts.first().copied(), sch.pin_position(w.from.element, w.from.pin));
            assert_eq!(pts.last().copied(), sch.pin_position(w.to.element, w.to.pin));
        }
    }
    // lr4: Word Generator pin 16 trigger input.
    let p4 = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../labs_for_tests/lr4/kn/lr_4_d_trigger.ewb");
    if p4.is_file() {
        let imp = import_file(&p4).expect("lr4 d_trigger imports");
        let sch = &imp.schematic;
        let wg = sch.components.iter().find(|c| matches!(c.kind, ElementKind::Instrument(6))).unwrap();
        assert_eq!(wg.pin_position(16), Some(wg.position.offset(160, -5)));
        assert!(sch.component_pins(wg.id).iter().any(|(p, _)| *p == 16));
    }
}


#[test]
fn detached_wire_is_ignored_by_ewb_export_and_simulation_nets() {
    use ec_core::{Endpoint, Point, Schematic};
    use ec_ewb::export_schematic_ewb;
    let mut sch = Schematic::default();
    let a = sch.add_builtin(1, Point::new(100, 100), 0);
    let b = sch.add_builtin(1, Point::new(200, 100), 0);
    let w = sch.add_wire(
        Endpoint { element: a, pin: 1 },
        Endpoint { element: b, pin: 0 },
    );
    assert!(sch.set_wire_end_free(w, true, Point::new(80, 140)));
    assert!(sch.nets().is_empty());
    let bytes = export_schematic_ewb(&sch, &Header::canonical("detached", 2)).unwrap();
    let imp = import_bytes(&bytes, "detached").unwrap();
    assert_eq!(imp.schematic.components.len(), 2);
    assert_eq!(imp.schematic.wires.len(), 0, ".ewb export omits detached wires");
    assert!(imp.decoded.checksum_valid == Some(true));
}
